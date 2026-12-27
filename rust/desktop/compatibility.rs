//! The preview is read-only. Publishing the copy repeats the checks using
//! the actual working document, including edits made since its last save.
use super::*;
use tamus::compatibility::Review;

impl Editor {
    pub(super) fn open_ramus_copy(&mut self) {
        let result = self.project().ramus_review();
        if let Some(review) = self.result(result) {
            self.dialog = Some(Dialog::RamusCopy(Box::new(review)));
        }
    }

    pub(super) fn ramus_copy_dialog(&mut self, ui: &mut Ui, review: &Review) -> bool {
        let available = ui.ctx().screen_rect().size();
        ui.set_width((available.x - 96.).clamp(310., 510.));
        ui.heading("Копия для Java Ramus");
        ui.label(subtle(
            "RSF с текущими правками  ·  Исходный файл останется на месте",
        ));
        let mut keep = true;
        egui::ScrollArea::vertical().id_salt("compatibility").max_height((available.y-228.).clamp(96.,340.)).show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            egui::Grid::new("compat-counts").num_columns(4).spacing(vec2(22.,6.)).show(ui,|ui| {
                for (left,l,right,r) in [
                    ("Моделей",review.models,"Листов",review.sheets),
                    ("Блоков",review.blocks,"Стрелок",review.arrows),
                    ("Отчётов",review.reports,"Модулей",review.required),
                ] {
                    ui.label(subtle(left));ui.strong(l.to_string());
                    ui.label(subtle(right));ui.strong(r.to_string());ui.end_row();
                }
            });
            ui.separator();
            if review.unused_doc_way {
                ui.colored_label(palette().amber,"В проекте указан пустой модуль Doc.Way");
                ui.label("В копии уберём требование этого модуля из списка загрузки. Обе таблицы и их описания сохранятся.");
            }
            if review.can_export() {
                ui.colored_label(palette().ocean,"Модули для копии проверены");
                ui.label("Перед записью Tamus заново откроет копию в памяти, сверит объекты и вложения. Проверьте отчёты и печать в своей версии Ramus.");
            } else {
                ui.colored_label(palette().danger,"Нужна версия Ramus с дополнительными модулями");
                ui.label("В проверенной версии нет следующих модулей. Для защиты данных подготовка копии остановлена.");
                for name in &review.missing {ui.monospace(name);}
                ui.label("Обычное сохранение RSF оставит требования модулей на месте.");
            }
            if review.manual_owners>0 {
                ui.separator();
                ui.label(format!("Ручные назначения, которые могут отличаться в XML-отчётах Ramus, — {}.",review.manual_owners));
                if ui.button("Проверить ответственных…").clicked(){
                    self.open_owners();
                    keep=false;
                }
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if review.can_export() && primary(ui, "Сохранить копию…").clicked() {
                self.file_task(FileTask::RamusCopy);
                keep = false;
            }
            if ui.button("Копировать сводку").clicked() {
                ui.ctx().copy_text(review.summary());
                self.notify("Сводка совместимости скопирована");
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}
