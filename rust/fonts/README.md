# Встроенные шрифты Tamus

[Руководство](../../RUST.md) · [Лицензия Tamus](../../LICENSE)

| Где используется | Семейство | Условия |
| --- | --- | --- |
| Интерфейс | Golos Text | [SIL OFL 1.1](Golos-OFL.txt) |
| Диаграммы и отчёты | Liberation Sans, Serif и Mono | [Лицензия и атрибуция](LICENSE.txt) |

## Golos Text

В интерфейсе используется [Golos Text](https://github.com/google/fonts/tree/main/ofl/golostext) с начертаниями Regular и SemiBold. Авторские права и условия SIL OFL 1.1 находятся в [Golos-OFL.txt](Golos-OFL.txt). Исходный файл `GolosText[wght].ttf` из Google Fonts имеет идентификатор Git `7b0910806bc5fb676537ef04cf14bfeef301c593`.

Для воспроизведения статических файлов egui поместите исходный вариативный шрифт указанной ревизии в этот каталог. Установите fontTools и выполните код Python в рабочей копии. Он перезапишет два файла Golos Text.

```python
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

font = TTFont("GolosText[wght].ttf", recalcTimestamp=False)
for name, weight in [("Regular", 400), ("SemiBold", 600)]:
    result = instantiateVariableFont(
        font, {"wght": weight}, inplace=False, updateFontNames=True
    )
    result.save(f"GolosText-{name}.ttf")
```

## Liberation

Для диаграмм используется Liberation Sans. Отчёты также поддерживают Liberation Serif и Liberation Mono. Во всех трёх семействах включены начертания Regular, Italic, Bold и BoldItalic. Файлы взяты без изменений из пакета `fonts-liberation` версии `1:2.1.5-3` Debian, каталог `/usr/share/fonts/truetype/liberation/`. Условия лицензии находятся в [LICENSE.txt](LICENSE.txt). Встроенные шрифты сохраняют метрики текста при печати на разных системах.
