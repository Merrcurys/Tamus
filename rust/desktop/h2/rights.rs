//! Offline review of the exact groups and inactive profiles that would be
//! created. Resolve list entries lazily so a large group stays responsive.
use super::*;
use tamus::h2::{AccessPlan, SourceGroup};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum List {
    #[default]
    Groups,
    Profiles,
    Omitted,
}

#[derive(Default)]
pub(super) struct Review {
    list: List,
    query: String,
    matches: Vec<usize>,
    selected: Option<usize>,
}

fn is_direction(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn label(plan: &AccessPlan, id: Id) -> String {
    let name = plan.labels.get(&id).map_or("", String::as_str);
    let shown = name
        .chars()
        .filter(|c| !c.is_control() && !is_direction(*c))
        .take(128)
        .collect::<String>();
    format!("#{id}  {shown}")
}

fn summary(plan: &AccessPlan, group: &SourceGroup) -> String {
    if group.administrator {
        "Права администратора Ramus не переносятся".into()
    } else if let Some(target) = plan.target(group) {
        let models = target.models.len();
        let data = target.catalogs.len();
        let skipped = group.omitted.len();
        format!("Моделей {models} · классификаторов {data} · пропущено {skipped}")
    } else {
        "Нет применимых прав. Группа не будет создана.".into()
    }
}

fn rows(plan: &AccessPlan, group: &SourceGroup) -> usize {
    let grants = plan
        .target(group)
        .map_or(0, |g| g.models.len() + g.catalogs.len());
    grants + group.omitted.len() + group.members.len()
}

fn entry(plan: &AccessPlan, group: &SourceGroup, mut row: usize) -> String {
    if let Some(target) = plan.target(group) {
        if let Some(m) = target.models.get(row) {
            let name = label(plan, m.qualifier);
            return format!("Модель · {name} · корень #{}", m.root);
        }
        row -= target.models.len();
        if let Some(&id) = target.catalogs.get(row) {
            return format!("Значения классификатора · {}", label(plan, id));
        }
        row -= target.catalogs.len();
    }
    if let Some(id) = group.omitted.get(row) {
        return format!("Пропущено · классификатор #{id}");
    }
    row -= group.omitted.len();
    match group.members.get(row).and_then(|&id| plan.member(id)) {
        Some(m) => format!("Участник · {} · {}", m.name, m.role.label()),
        None => "Участник не найден".into(),
    }
}

impl Review {
    pub(super) fn new(plan: &AccessPlan) -> Self {
        let mut state = Self::default();
        state.search(plan);
        state
    }

    fn search(&mut self, plan: &AccessPlan) {
        let part = self.query.trim().to_lowercase();
        let matches = |s: &str| part.is_empty() || s.to_lowercase().contains(&part);
        self.matches.clear();
        self.selected = None;
        if self.list == List::Profiles {
            for (i, person) in plan.profiles.iter().enumerate() {
                if matches(&person.name) {
                    self.matches.push(i);
                }
            }
        } else {
            for (i, g) in plan.source.iter().enumerate() {
                let omitted = g.target.is_none() || !g.omitted.is_empty();
                if (self.list == List::Groups || omitted) && matches(&g.name) {
                    self.matches.push(i);
                }
            }
        }
    }

    fn index(&mut self, ui: &mut Ui, plan: &AccessPlan, height: f32) {
        let before = self.list;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.list, List::Groups, "Группы");
            ui.selectable_value(&mut self.list, List::Profiles, "Участники");
            ui.selectable_value(&mut self.list, List::Omitted, "Пропуски");
        });
        if self.list != before {
            self.query.clear();
        }
        let query = egui::TextEdit::singleline(&mut self.query)
            .hint_text("Найти по имени")
            .desired_width(f32::INFINITY);
        if ui.add(query).changed() || self.list != before {
            self.search(plan);
        }
        let count = self.matches.len();
        ui.label(subtle(format!("Найдено · {count}")));
        egui::ScrollArea::vertical()
            .id_salt(("access-list", self.list, &self.query))
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 27., count, |ui, range| {
                for n in range {
                    let i = self.matches[n];
                    let text = if self.list == List::Profiles {
                        let m = &plan.profiles[i];
                        format!("{} · {}", m.name, m.role.label())
                    } else {
                        let g = &plan.source[i];
                        format!("{} · {}", g.name, summary(plan, g))
                    };
                    let width = ui.available_width();
                    let name = text.as_str();
                    let row = egui::Button::new(name).truncate();
                    let response = ui.add_sized([width, 27.], row).on_hover_text(name);
                    if response.clicked() {
                        self.selected = Some(i);
                    }
                }
            });
    }

    fn details(&self, ui: &mut Ui, plan: &AccessPlan, height: f32, index: usize) {
        let lines = egui::ScrollArea::vertical()
            .id_salt(("access-detail", self.list, index))
            .max_height(height)
            .auto_shrink([false, true]);
        let line = |ui: &mut Ui, text: String| {
            let item = egui::Label::new(text.as_str()).truncate();
            let width = ui.available_width();
            ui.add_sized([width, 25.], item).on_hover_text(text);
        };
        if self.list == List::Profiles {
            let member = &plan.profiles[index];
            let title = format!("{} · {}", member.name, member.role.label());
            ui.label(bold(title, 16.));
            let assigned = plan
                .source
                .iter()
                .filter(|g| g.members.binary_search(&member.id).is_ok())
                .collect::<Vec<_>>();
            if assigned.is_empty() {
                ui.label("Участник не входит ни в одну группу Ramus.");
            }
            lines.show_rows(ui, 25., assigned.len(), |ui, range| {
                for n in range {
                    let group = assigned[n];
                    let status = summary(plan, group);
                    line(ui, format!("{} · {status}", group.name));
                }
            });
        } else {
            let group = &plan.source[index];
            ui.label(bold(&group.name, 16.));
            ui.label(subtle(summary(plan, group)));
            let count = rows(plan, group);
            lines.show_rows(ui, 25., count, |ui, range| {
                for n in range {
                    line(ui, entry(plan, group, n));
                }
            });
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, plan: &AccessPlan) -> bool {
        ui.heading("Сверка прав");
        ui.label("Все профили отключены. Права станут доступны после выдачи новых ключей.");
        let height = (ui.ctx().screen_rect().height() - 337.).clamp(83., 355.);
        if let Some(index) = self.selected {
            self.details(ui, plan, height, index);
        } else {
            self.index(ui, plan, height);
        }
        ui.separator();
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            if self.selected.is_some() && ui.button("К списку").clicked() {
                self.selected = None;
            }
            if primary(ui, "К переносу").clicked() {
                leave = true;
            }
        });
        leave
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::team::{Group, Member, ModelAccess, Role};

    fn example() -> AccessPlan {
        let model = ModelAccess {
            root: 91,
            qualifier: 17,
        };
        let sales = Group {
            id: 1,
            name: "Продажи".into(),
            models: vec![model],
            catalogs: vec![20],
        };
        let person = Member {
            id: 1,
            name: "Мария".into(),
            role: Role::Editor,
            active: false,
            groups: vec![1],
        };
        let source = vec![
            SourceGroup {
                name: sales.name.clone(),
                target: Some(1),
                administrator: false,
                omitted: vec![40],
                members: vec![1],
            },
            SourceGroup {
                name: "admin".into(),
                target: None,
                administrator: true,
                omitted: vec![],
                members: vec![1],
            },
        ];
        let labels = [(17, "Доставка".into()), (20, "Клиенты".into())].into();
        AccessPlan {
            groups: vec![sales],
            profiles: vec![person],
            source,
            labels,
        }
    }

    #[test]
    fn rights_list_keeps_unresolved_grants_separate_and_searches_disabled_profiles() {
        let plan = example();
        let mut state = Review::new(&plan);
        let source = &plan.source[0];
        assert_eq!(rows(&plan, source), 4);
        let line = |n| entry(&plan, source, n);
        assert!(line(0).contains("Доставка") && line(0).contains("#91"));
        assert!(line(1).contains("Клиенты"));
        assert!(line(2).contains("Пропущено") && line(2).contains("#40"));
        assert!(line(3).contains("Мария"));
        let admin = &plan.source[1];
        assert!(summary(&plan, admin).contains("не переносятся"));
        assert_eq!(rows(&plan, admin), 1);
        state.list = List::Omitted;
        state.search(&plan);
        assert_eq!(state.matches, [0, 1]);
        state.query = " проДАЖ ".into();
        state.search(&plan);
        assert_eq!(state.matches, [0]);
        state.list = List::Profiles;
        state.selected = Some(1);
        state.search(&plan);
        assert!(state.matches.is_empty() && state.selected.is_none());
        state.query = "МАРИЯ".into();
        state.search(&plan);
        assert_eq!(state.matches, [0]);
        assert!(!plan.profiles[0].active);
    }

    #[test]
    fn rights_dialog_shows_omissions_and_both_memberships_in_a_small_window() {
        use crate::desktop::test_window::text_positions;
        let ctx = Context::default();
        theme::install(&ctx);
        let plan = example();
        let size = vec2(640., 480.);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, size);
        let read = |list, selected| {
            let mut state = Review::new(&plan);
            state.list = list;
            state.search(&plan);
            state.selected = selected;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!state.show(ui, &plan));
                });
            });
            let mut visible = Vec::new();
            for s in output.shapes {
                text_positions(&s.shape, s.clip_rect.intersect(screen), &mut visible);
            }
            visible.into_iter().map(|(s, _)| s).collect::<Vec<_>>()
        };
        let index = read(List::Omitted, None);
        assert!(index.iter().any(|s| s.contains("Найдено · 2")));
        assert!(index.iter().any(|s| s == "К переносу"));
        let lines = read(List::Groups, Some(0));
        assert!(lines.iter().any(|s| s.contains("классификатор #40")));
        assert!(lines.iter().any(|s| s.contains("Мария")));
        assert!(lines.iter().any(|s| s == "К списку"));
        let profile = read(List::Profiles, Some(0));
        assert!(profile.iter().any(|s| s.starts_with("Продажи ·")));
        assert!(profile.iter().any(|s| s.starts_with("admin ·")));
    }
}
