# Шрифты Tamus

В интерфейсе используется [Golos Text](https://github.com/google/fonts/tree/main/ofl/golostext) с начертаниями Regular и SemiBold. Авторские права и условия SIL OFL 1.1 находятся в [Golos-OFL.txt](Golos-OFL.txt). Исходный файл `GolosText[wght].ttf` из Google Fonts имеет идентификатор Git `7b0910806bc5fb676537ef04cf14bfeef301c593`.

Чтобы воспроизвести статические файлы для egui, выполните в этом каталоге с установленным fontTools следующий код Python.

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

Для диаграмм используется Liberation Sans. Отчёты также поддерживают Liberation Serif и Liberation Mono. Во всех трёх семействах включены начертания Regular, Italic, Bold и BoldItalic. Файлы взяты без изменений из пакета `fonts-liberation` версии `1:2.1.5-3` Debian, каталог `/usr/share/fonts/truetype/liberation/`. Условия лицензии находятся в [LICENSE.txt](LICENSE.txt). Встроенные шрифты сохраняют метрики текста при печати на разных системах.
