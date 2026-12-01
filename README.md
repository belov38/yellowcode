# Yellowcode

Командная строка для конфигураций, файловых баз и серверов 1С: для разработчиков, скриптов и ИИ-агентов. Читает `.cf`, `.cfe`, `.dt`, `1Cv8.1CD` и резервные копии MS SQL Server без платформы 1С, выполняет запросы к файловой базе, работает с сервером 1С как тонкий клиент. macOS, Windows и Linux. Есть и приложение с окном для просмотра. Ранняя версия.

Чтение файлы не меняет. Команды, которые меняют данные, перечислены в `yellowcode --help`; `YELLOWCODE_READONLY=1` их запрещает.

Скачать — [Releases](https://github.com/belov38/yellowcode/releases). Документация — [yellowcode.dev](https://yellowcode.dev/).

## Установка

```sh
npx @belov.ai/yellowcode --help        # Node.js 18+, запуск без установки
npm install -g @belov.ai/yellowcode    # установка: дальше просто yellowcode

uvx yellowcode --help                  # Python 3.8+, запуск без установки
pipx install yellowcode                # установка; или pip install yellowcode
```

Linux x86_64 и ARM64 с glibc 2.36+, macOS Apple Silicon, Windows x64.

Приложение с окном, Homebrew, Scoop, репозитории APT и DNF, установщики `.dmg`, `.exe`, `.deb`, `.rpm`, `.AppImage` — [страница установки](https://yellowcode.dev/start/install/).

## Что можно сделать

Источник — файл `.cf`, `.dt`, файловая база (`1Cv8.1CD` или каталог базы); для расширений — `.cfe`. Без установки вместо `yellowcode` пишите `npx @belov.ai/yellowcode` или `uvx yellowcode`.

### Посмотреть конфигурацию без Конфигуратора

```sh
yellowcode config metadata tree configuration.cf --kind Справочник,Документ --depth 2 --format text
yellowcode config module outline configuration.cf ОбщийМодуль.Пользователи
yellowcode config module show configuration.cf Справочник.Пользователи.МодульОбъекта --procedure ПередЗаписью
```

Подробнее — [Конфигурация](https://yellowcode.dev/guide/configuration/).

### Найти, где используется объект, и выгрузить исходники

```sh
yellowcode config grep -F РегистрНакопления.Продажи configuration.cf -C 2
yellowcode config export configuration.cf --subsystem СтандартныеПодсистемы.Пользователи --output users-src
```

Выгрузка раскладывает модули и макеты по каталогам, как выгрузка конфигуратора в файлы.

### Посмотреть перехваты расширения

```sh
yellowcode ext intercepts extension.cfe --format text
```

### Выполнить запрос к файловой базе

```sh
yellowcode ib query base --text 'ВЫБРАТЬ ПЕРВЫЕ 10 Код, Наименование ИЗ Справочник.Валюты' --format json
```

Подробнее — [Файловая база](https://yellowcode.dev/guide/infobase/).

### Открыть файловую базу, если пароль неизвестен

Сначала закройте базу в 1С и сделайте копию каталога: команда пишет прямо в файл базы.

```sh
yellowcode ib users list base
yellowcode ib users clear-password base Администратор --confirm
```

Подробнее — [FAQ](https://yellowcode.dev/faq/).

### Развернуть выгрузку DT без 1С

```sh
yellowcode convert backup.dt --to cf --output configuration.cf                        # только конфигурация
yellowcode convert backup.dt --to 1cd --output new-base/1Cv8.1CD --without-users      # база без пользователей
```

Каталог `new-base` создайте заранее. База без пользователей открывается без входа, с полными правами. Подробнее — [Конвертация](https://yellowcode.dev/guide/convert/).

### Получить CF из резервной копии MS SQL Server

```sh
yellowcode bak convert base.bak --to cf --output base.cf
```

SQL Server для этого не нужен; сжатые копии — через `--server`. Подробнее — [CF, DT и 1CD из копии](https://yellowcode.dev/guide/bak-convert/).

### Забрать конфигурацию и базу с сервера 1С

```sh
yellowcode remote info http://server/base                                # сводка, вход без пользователя
yellowcode remote cf 'Srvr="server:1541";Ref="base";' --out base.cf      # конфигурация по /S, как Конфигуратор
yellowcode remote dt tcp://server/base --user Администратор --password-env YC_PASSWORD --out base.dt
```

Для выгрузки DT нужно право «Администрирование», на время выгрузки база занята. Пароль передаётся только через переменную окружения или stdin.

### Сформировать отчёт на сервере 1С

```sh
yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --report Отчет.Остатки \
  --set 'Период=2026-01-01..2026-03-31' --format csv > report.csv
```

Так же работают списки, объекты, формы, печать и запись. Подробнее — [Сервер 1С](https://yellowcode.dev/guide/remote/).

### Дать работу с 1С ИИ-агенту

Агент вызывает `yellowcode` как обычную программу и читает `yellowcode <команда> --help`. С `YELLOWCODE_READONLY=1` команды, которые меняют данные, отказывают; давайте агенту копию базы. Готовый фрагмент для файла инструкций агента — [Быстрый старт](https://yellowcode.dev/start/quick-start/#ии-агент), документация для агентов — [`llms.txt`](https://yellowcode.dev/llms.txt).

## Совместимость

Проверенные версии БП, УНФ, ЗУП, ERP, Документооборота и БСП, результаты открытия и известные проблемы — [матрица совместимости](https://yellowcode.dev/compatibility/).

Справка по любой команде — `yellowcode <команда> --help`, в конце `yellowcode --help` — коды выхода и переменные окружения.
