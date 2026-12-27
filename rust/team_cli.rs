//! Server administration uses an explicit local directory. Remote client
//! commands take a key file, never a secret on the command line.
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand, ValueEnum};
use std::{
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
};
use tamus::{Project, storage::read_file, tabular::extension, team::*};

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Access {
    /// Только просмотр и получение копий
    Viewer,
    /// Просмотр и добавление версий
    Editor,
}
impl From<Access> for Role {
    fn from(value: Access) -> Self {
        match value {
            Access::Viewer => Role::Viewer,
            Access::Editor => Role::Editor,
        }
    }
}

#[derive(Subcommand)]
pub(super) enum Admin {
    /// Создать отдельное хранилище из проекта
    Init {
        folder: PathBuf,
        input: PathBuf,
        #[arg(long)]
        name: String,
        /// Журнал v3 с повторным использованием неизменившихся частей RSF
        #[arg(long)]
        compact: bool,
    },
    /// Выдать участнику персональный ключ в новый файл
    Grant {
        folder: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, value_enum, default_value = "viewer")]
        role: Access,
        /// Номера групп с доступом на запись к моделям
        #[arg(long = "group", value_delimiter = ',')]
        groups: Vec<u64>,
        #[arg(long)]
        key: PathBuf,
    },
    /// Показать номера и названия моделей в текущей версии
    Models { folder: PathBuf },
    /// Показать номера и названия пользовательских классификаторов
    Catalogs { folder: PathBuf },
    /// Вывести группы редактирования, их модели и классификаторы
    Groups { folder: PathBuf },
    /// Создать группу или заменить её настройки по номеру
    Group {
        folder: PathBuf,
        #[arg(long)]
        id: Option<u64>,
        #[arg(long)]
        name: String,
        /// Модели для редактирования диаграмм
        #[arg(
            long = "model",
            required_unless_present = "catalogs",
            value_delimiter = ','
        )]
        models: Vec<tamus::Id>,
        /// Классификаторы для редактирования значений существующих записей
        #[arg(long = "catalog", value_delimiter = ',')]
        catalogs: Vec<tamus::Id>,
    },
    /// Заменить группы участника или явно вернуть доступ ко всему проекту
    Assign {
        folder: PathBuf,
        id: u64,
        #[arg(
            long = "group",
            value_delimiter = ',',
            required_unless_present = "all_models"
        )]
        groups: Vec<u64>,
        #[arg(long, conflicts_with = "groups")]
        all_models: bool,
    },
    /// Список участников, их номеров, прав и доступного места
    Members { folder: PathBuf },
    /// Изменить права ранее выданного ключа
    Role {
        folder: PathBuf,
        id: u64,
        #[arg(value_enum)]
        role: Access,
    },
    /// Отозвать ключ участника
    Revoke { folder: PathBuf, id: u64 },
    /// Задать объём истории проекта в МиБ
    Quota { folder: PathBuf, mib: u64 },
    /// Проверить журнал и прочитать все версии проекта
    Verify { folder: PathBuf },
    /// Сохранить историю в новый каталог без активных ключей участников
    Backup {
        folder: PathBuf,
        destination: PathBuf,
        /// Перенести версии в компактный журнал v3
        #[arg(long, conflicts_with = "full")]
        compact: bool,
        /// Развернуть каждую версию в отдельный RSF для старого сервера
        #[arg(long)]
        full: bool,
    },
    /// Запустить сервер на локальном адресе
    Serve {
        folder: PathBuf,
        #[arg(long,default_value=DEFAULT_ADDRESS)]
        listen: SocketAddr,
    },
}
fn data(path: &Path) -> Result<Vec<u8>> {
    if extension(path) == "rsf" {
        let data = read_file(path)?;
        Project::from_rsf(&data)?;
        Ok(data)
    } else {
        Project::open(path)?.rsf()
    }
}

fn show_group(out: &mut impl Write, group: &Group) -> Result<()> {
    let ids = group
        .models
        .iter()
        .map(|m| format!("#{}", m.root))
        .collect::<Vec<_>>()
        .join(", ");
    let label = if ids.is_empty() {
        "нет доступных моделей".to_owned()
    } else {
        format!("модели {ids}")
    };
    let catalogs = group
        .catalogs
        .iter()
        .map(|q| format!("#{q}"))
        .collect::<Vec<_>>()
        .join(", ");
    if catalogs.is_empty() {
        writeln!(out, "Группа #{} · {} · {label}", group.id, group.name)?;
    } else {
        writeln!(
            out,
            "Группа #{} · {} · {label} · поля классификаторов {catalogs}",
            group.id, group.name
        )?;
    }
    Ok(())
}
fn membership(member: &Member) -> String {
    let label = if member.active {
        member.role.label().to_string()
    } else {
        format!("Без доступа · образец · {}", member.role.label())
    };
    if member.groups.is_empty() {
        return label;
    }
    let ids = member
        .groups
        .iter()
        .map(|v| format!("#{v}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{label} · группы {ids}")
}
fn audit_size(out: &mut impl Write, audit: Audit) -> Result<()> {
    writeln!(
        out,
        "Полных RSF · {} · компактных версий · {} · занято {:.2} МиБ",
        audit.objects - audit.deltas,
        audit.deltas,
        audit.bytes as f64 / 1048576.
    )?;
    if audit.deltas > 0 {
        writeln!(
            out,
            "Отдельные файлы заняли бы {:.2} МиБ · сэкономлено {:.1}%",
            audit.original_bytes as f64 / 1048576.,
            (audit.original_bytes - audit.bytes) as f64 * 100. / audit.original_bytes as f64
        )?;
    }
    Ok(())
}
impl Admin {
    pub fn run(self, out: &mut impl Write) -> Result<()> {
        match self {
            Self::Init {
                folder,
                input,
                name,
                compact,
            } => {
                let create = if compact {
                    Repository::init_compact
                } else {
                    Repository::init
                };
                let repo = create(&folder, &name, &data(&input)?)?;
                writeln!(out, "Создан проект «{name}» · {}", repo.path().display())?;
            }
            Self::Serve { folder, listen } => {
                let repo = Repository::open(&folder)?;
                let server = Server::bind(repo, listen)?;
                writeln!(out, "Сервер Tamus · http://{}", server.address())?;
                out.flush()?;
                server.wait()?;
            }
            Self::Models { folder } => {
                for (m, name) in Repository::open(&folder)?.models()? {
                    writeln!(out, "#{} · {}", m.root, name)?;
                }
            }
            Self::Catalogs { folder } => {
                for (id, name) in Repository::open(&folder)?.catalogs()? {
                    writeln!(out, "#{id} · {name}")?;
                }
            }
            Self::Groups { folder } => {
                for g in Repository::open(&folder)?.groups()? {
                    show_group(out, &g)?;
                }
            }
            Self::Group {
                folder,
                id,
                name,
                models,
                catalogs,
            } => {
                let g =
                    Repository::open(&folder)?.set_group_scope(id, &name, &models, &catalogs)?;
                show_group(out, &g)?;
            }
            Self::Assign {
                folder,
                id,
                groups,
                all_models,
            } => {
                let repo = Repository::open(&folder)?;
                let m = if all_models {
                    repo.allow_all_models(id)?
                } else {
                    repo.assign(id, &groups)?
                };
                writeln!(out, "#{} · {} · {}", m.id, m.name, membership(&m))?;
            }
            Self::Grant {
                folder,
                name,
                role,
                groups,
                key,
            } => {
                let repo = Repository::open(&folder)?;
                let member = repo.grant_to_file(&name, role.into(), &groups, &key)?;
                writeln!(
                    out,
                    "#{} · {} · {} · {}",
                    member.id,
                    member.name,
                    membership(&member),
                    key.display()
                )?;
                writeln!(
                    out,
                    "Передайте ключ только этому участнику по защищённому каналу."
                )?;
            }
            Self::Verify { folder } => {
                let audit = Repository::open(&folder)?.verify()?;
                writeln!(out, "Проверено версий · {}", audit.versions)?;
                audit_size(out, audit)?;
            }
            Self::Backup {
                folder,
                destination,
                compact,
                full,
            } => {
                let repo = Repository::open(&folder)?;
                let audit = if compact || full {
                    repo.backup_as(&destination, compact)?
                } else {
                    repo.backup(&destination)?
                };
                audit_size(out, audit)?;
                writeln!(
                    out,
                    "Сохранено версий · {} · {}. Для работы с копией выдайте новые ключи.",
                    audit.versions,
                    destination.display()
                )?;
            }
            Self::Members { folder } => {
                let repo = Repository::open(&folder)?;
                let (used, limit) = repo.usage()?;
                writeln!(
                    out,
                    "Занято {:.1} из {} МиБ",
                    used as f64 / 1048576.,
                    limit / 1048576
                )?;
                for m in repo.members()? {
                    writeln!(out, "#{} · {} · {}", m.id, m.name, membership(&m))?;
                }
            }
            Self::Role { folder, id, role } => {
                let m = Repository::open(&folder)?.change_role(id, role.into())?;
                writeln!(out, "#{} · {} · {}", m.id, m.name, membership(&m))?;
            }
            Self::Revoke { folder, id } => {
                Repository::open(&folder)?.revoke(id)?;
                writeln!(out, "Доступ участника #{id} отозван")?;
            }
            Self::Quota { folder, mib } => {
                Repository::open(&folder)?.set_quota(mib)?;
                writeln!(out, "Лимит проекта · {mib} МиБ")?;
            }
        }
        Ok(())
    }
}
#[derive(Args)]
pub(super) struct Team {
    /// Номер ветки проекта. По умолчанию открывается главная
    #[arg(long, default_value_t = 0)]
    branch: u64,
    /// Адрес проекта на сервере Tamus
    #[arg(long, default_value = "http://127.0.0.1:7492")]
    server: String,
    /// Путь к личному файлу .tamus-key
    #[arg(long)]
    key: PathBuf,
    /// Файл PEM с сертификатом внутреннего центра сертификации для HTTPS
    #[arg(long)]
    ca: Option<PathBuf>,
    /// Вывод для автоматической обработки
    #[arg(long)]
    json: bool,
    #[command(subcommand)]
    action: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Ветки проекта, родительские версии и комментарии
    Branches,
    /// Создать ветку от указанной версии выбранной ветки
    Fork {
        #[arg(long)]
        base: u64,
        #[arg(long, short = 'm')]
        message: String,
    },
    /// Изменить комментарий выбранной ветки после проверки номера правки
    Comment {
        #[arg(long)]
        generation: u64,
        #[arg(long, short = 'm')]
        message: String,
    },
    /// Собрать локальный результат и последнюю версию сервера в новом файле
    Merge {
        input: PathBuf,
        output: PathBuf,
        /// Номер версии, которую вы редактировали
        #[arg(long)]
        base: u64,
        /// При конфликтах отдать предпочтение одной стороне
        #[arg(long, value_enum)]
        prefer: Option<Preference>,
    },
    /// Заменить свой ключ и сохранить его в новый файл .tamus-key
    ChangeKey { output: PathBuf },
    /// Сохранить исходную версию, черновик и версию сервера в новом ZIP для ручной сверки
    Review {
        input: PathBuf,
        output: PathBuf,
        /// Номер исходной версии черновика
        #[arg(long)]
        base: u64,
        /// С чем сверить черновик. По умолчанию с последней версией ветки
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Текущая версия проекта и мои права
    Status,
    /// До ста последних версий
    Log {
        #[arg(long)]
        before: Option<u64>,
    },
    /// Скачать версию в новый файл RSF
    Download {
        output: PathBuf,
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Сравнить локальные изменения с версией сервера
    Compare {
        input: PathBuf,
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Опубликовать изменения к указанной версии
    Publish {
        input: PathBuf,
        #[arg(long)]
        base: u64,
        #[arg(short, long)]
        message: String,
    },
}
fn show(out: &mut impl Write, r: &Revision) -> Result<()> {
    writeln!(
        out,
        "№{} · {} · {} · {}",
        r.number,
        r.time
            .with_timezone(&chrono::Local)
            .format("%d.%m.%Y %H:%M"),
        r.author,
        r.message
    )?;
    Ok(())
}
fn json(out: &mut impl Write, value: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    writeln!(out)?;
    Ok(())
}
impl Team {
    pub fn run(self, out: &mut impl Write) -> Result<()> {
        let client = Client::with_ca(&self.server, Key::read(&self.key)?, self.ca.as_deref())?;
        let client = if self.branch == 0 {
            client
        } else {
            client.activate_branch(self.branch)?
        };
        let get = |n: Option<u64>| -> Result<Revision> {
            if let Some(n) = n {
                client.revision(n)
            } else {
                Ok(client.info()?.head)
            }
        };
        let r = match self.action {
            Action::Branches => {
                let branches = client.branches()?;
                if self.json {
                    return json(out, &branches);
                }
                for b in branches {
                    let from = b.parent.map_or_else(
                        || "Главная".into(),
                        |parent| format!("из ветки №{parent} версии №{}", b.origin),
                    );
                    writeln!(
                        out,
                        "{}#{} · {} · {} · версия №{} · правка {} · {}",
                        if b.id == self.branch { "→ " } else { "" },
                        b.id,
                        b.reason,
                        from,
                        b.head,
                        b.generation,
                        b.author
                    )?;
                }
                return Ok(());
            }
            Action::Fork { base, message } => {
                let b = client.create_branch(base, &message)?;
                if self.json {
                    return json(out, &b);
                }
                writeln!(
                    out,
                    "Создана ветка №{} · {} · для продолжения укажите --branch {}",
                    b.id, b.reason, b.id
                )?;
                return Ok(());
            }
            Action::Comment {
                generation,
                message,
            } => {
                let b = client.edit_branch_comment(generation, &message)?;
                if self.json {
                    return json(out, &b);
                }
                writeln!(
                    out,
                    "Ветка №{} · {} · правка {}",
                    b.id, b.reason, b.generation
                )?;
                return Ok(());
            }
            Action::ChangeKey { output } => {
                let (_, info) = client.replace_key(&output)?;
                if self.json {
                    return json(out, &info);
                }
                writeln!(
                    out,
                    "Новый ключ подтверждён  ·  {}  ·  {}",
                    info.member.name, info.title
                )?;
                return Ok(());
            }
            Action::Status => {
                let info = client.info()?;
                if self.json {
                    return json(out, &info);
                }
                writeln!(
                    out,
                    "{} · {} · {}",
                    info.title,
                    info.member.name,
                    info.member.role.label()
                )?;
                for group in &info.groups {
                    show_group(out, group)?;
                }
                info.head
            }
            Action::Log { before } => {
                let entries = client.history(before)?;
                if self.json {
                    return json(out, &entries);
                }
                for r in &entries {
                    show(out, r)?;
                }
                return Ok(());
            }
            Action::Merge {
                input,
                output,
                base,
                prefer,
            } => {
                let info = client.info()?;
                let initial = client.open(&client.revision(base)?)?;
                let latest = client.open(&info.head)?;
                let mut log = Vec::new();
                merge_into(
                    &initial,
                    &Project::open(&input)?,
                    &latest,
                    &output,
                    prefer,
                    &mut log,
                )
                .inspect_err(|_| {
                    if !self.json {
                        let _ = out.write_all(&log);
                    }
                })?;
                if self.json {
                    return json(out, &info.head);
                }
                out.write_all(&log)?;
                writeln!(
                    out,
                    "Проверьте результат перед публикацией от версии №{}.",
                    info.head.number
                )?;
                return Ok(());
            }
            Action::Review {
                input,
                output,
                base,
                revision,
            } => {
                ensure!(
                    extension(&input) == "rsf",
                    "Для сверки укажите локальный файл RSF"
                );
                let draft = read_file(&input)?;
                let first = client.revision(base)?;
                let last = get(revision)?;
                client.write_review(&first, &draft, &last, &output)?;
                let branch = client.branch_id();
                if self.json {
                    return json(
                        out,
                        &serde_json::json!({"branch":branch,"base":base,"remote":last.number}),
                    );
                }
                writeln!(
                    out,
                    "Сверка версий №{base} и №{} · в архиве три RSF с вложениями",
                    last.number
                )?;
                return Ok(());
            }
            Action::Compare { input, revision } => {
                let r = get(revision)?;
                let diff = client.open(&r)?.compare(&Project::open(&input)?)?;
                if self.json {
                    return json(out, &diff);
                }
                show(out, &r)?;
                writeln!(out, "{}", diff.summary())?;
                for c in diff.changes {
                    writeln!(
                        out,
                        "{} · {} #{} · {}",
                        c.state.title(),
                        c.kind.title(),
                        c.id,
                        c.title
                    )?;
                }
                return Ok(());
            }
            Action::Download { output, revision } => {
                ensure!(
                    extension(&output) == "rsf",
                    "Для загрузки укажите файл с расширением .rsf"
                );
                let r = get(revision)?;
                let bytes = client.download(&r)?;
                Project::from_rsf(&bytes)?;
                tamus::storage::write_new(&output, &bytes)
                    .context("Укажите новый путь для загрузки")?;
                r
            }
            Action::Publish {
                input,
                base,
                message,
            } => client.publish(base, &message, &data(&input)?)?,
        };
        if self.json {
            json(out, &r)
        } else {
            show(out, &r)
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Preference {
    /// Для конфликтующих значений оставить локальную версию
    Local,
    /// Для конфликтующих значений принять вторую версию
    Remote,
}
pub(super) fn merge_into(
    base: &Project,
    local: &Project,
    remote: &Project,
    output: &Path,
    prefer: Option<Preference>,
    out: &mut impl Write,
) -> Result<()> {
    use tamus::merge::{Choices, Outcome, Pick, prepare};
    ensure!(
        matches!(extension(output).as_str(), "rsf" | "ramus"),
        "Укажите новый RSF или каталог Ramus"
    );
    ensure!(!output.try_exists()?, "Укажите новый путь для результата");
    let mut choices = Choices::new();
    let plan = prepare(base, local, remote, &choices)?;
    if !plan.reassigned.is_empty() {
        writeln!(
            out,
            "Сохраняются объекты обоих авторов. Изменения номеров в локальной копии"
        )?;
        for (old, new) in &plan.reassigned {
            writeln!(out, "    #{old}  →  #{new}")?;
        }
    }
    let result = match plan.outcome {
        Outcome::Ready(p) => p,
        Outcome::Review(items) => {
            writeln!(out, "Спорных значений · {}", items.len())?;
            for c in items {
                writeln!(
                    out,
                    "{}    ·    Было «{}»    ·    У меня «{}»    ·    Во второй версии «{}»",
                    c.title, c.original, c.local, c.remote
                )?;
                if let Some(side) = prefer {
                    choices.insert(
                        c.key,
                        match side {
                            Preference::Local => Pick::Local,
                            Preference::Remote => Pick::Remote,
                        },
                    );
                }
            }
            ensure!(
                prefer.is_some(),
                "Нужен выбор версии для спорных полей. Результат не записан."
            );
            let Outcome::Ready(p) = prepare(base, local, remote, &choices)?.outcome else {
                anyhow::bail!("Остались спорные поля")
            };
            p
        }
    };
    let delta = remote.compare(&result)?;
    super::save(&result, output)?;
    writeln!(out, "Изменения ко второй версии   ·   {}", delta.summary())?;
    Ok(())
}
