# Языковые данные

`model.bin` собирается из открытых корпусов командой `cargo run --release -p model-builder`
(сначала `docker/fetch-data.sh` скачивает исходники в `.cache/`; самой программе они не нужны).

| Источник | Авторы | Что даёт | Лицензия |
|---|---|---|---|
| [FrequencyWords](https://github.com/hermitdave/FrequencyWords) по данным [OpenSubtitles](https://www.opensubtitles.org) 2018 | Hermit Dave | частоты слов | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.ru) |
| [Tatoeba](https://tatoeba.org) | участники Tatoeba | пары соседних слов, частоты | [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/) |
| `slang_ru.txt`, `slang_en.txt` | участники Raskladka | сленг, сокращения, мат, термины | как у кода |

Исходные данные изменены: отобраны частые слова, посчитаны пары слов и сочетания букв, добавлен сленг.

Поэтому `model.bin`, в том числе внутри готовой программы, распространяется на условиях
[**CC BY-SA 4.0**](https://creativecommons.org/licenses/by-sa/4.0/deed.ru), а код проекта — MIT или Apache-2.0.

Каждое двадцатое предложение Tatoeba в модель не попадает: на них измеряется качество.
