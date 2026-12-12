# Yellowcode

Yellowcode — командная строка для 1С. Без установленной платформы найдёт процедуру в `.cf`, выполнит запрос к `1Cv8.1CD`, развернёт `.dt` в файловую базу. Читает расширения `.cfe` и резервные копии MS SQL Server, к серверу 1С подключается как тонкий клиент и сам работает как сервер 1С для тонкого клиента (`1cv8c /WS`), HTTP- и веб-сервисов. Есть и приложение с окном для просмотра.

Чтение файлы не меняет. Команды, которые меняют данные, перечислены в `yellowcode --help`; `YELLOWCODE_READONLY=1` их запрещает.

Ранняя версия. [Документация](https://yellowcode.dev/) · [Выпуски](https://github.com/belov38/yellowcode/releases)

## Установка

Попробовать без установки (Node.js 18+ или Python 3.8+):

```sh
npx @belov.ai/yellowcode --help
uvx yellowcode --help
```

Установить, чтобы вызывать просто `yellowcode`:

```sh
npm install -g @belov.ai/yellowcode
pipx install yellowcode
```

Windows x64, macOS на Apple Silicon, Linux x86_64 и ARM64 с glibc 2.36+. Приложение с окном, установщики и пакеты APT/DNF — на [странице установки](https://yellowcode.dev/start/install/).

## Что можно сделать

В примерах `configuration.cf` — файл конфигурации, `base` — каталог с `1Cv8.1CD`. Команды `yellowcode config` читают конфигурацию и из `.dt`, `1Cv8.1CD` или каталога базы.

### Найти строку в коде конфигурации

Текст в модулях, по две строки до и после совпадения:

```sh
yellowcode config grep -F РегистрНакопления.Продажи configuration.cf -C 2
```

С `--in code,queries` поиск идёт и по запросам схем компоновки данных.

### Посмотреть метаданные и прочитать процедуру

Справочники и документы, процедуры общего модуля с номерами строк, текст одной функции:

```sh
yellowcode config metadata tree configuration.cf --kind Справочник,Документ --depth 2 --format text
yellowcode config module outline configuration.cf ОбщийМодуль.Пользователи
yellowcode config module show configuration.cf ОбщийМодуль.Пользователи --procedure ТекущийПользователь
```

В окне приложения тот же файл открывает `yellowcode open configuration.cf`. Для модулей, поставленных без исходного текста, флаг `--restore` восстанавливает текст из скомпилированного образа. Подробнее — [Конфигурация](https://yellowcode.dev/guide/configuration/).

### Выгрузить исходники подсистемы

```sh
yellowcode config export configuration.cf --subsystem СтандартныеПодсистемы.Пользователи --output users-src
```

Модули и макеты ложатся в `users-src` так же, как в выгрузке конфигуратора в файлы. Каталог создаётся или должен быть пустым.

### Выполнить запрос к файловой базе

```sh
yellowcode ib query base --text 'ВЫБРАТЬ ПЕРВЫЕ 10 Код, Наименование ИЗ Справочник.Валюты' --format json
```

Подробнее — [Файловая база](https://yellowcode.dev/guide/infobase/).

### Получить CF или файловую базу из DT

```sh
yellowcode convert backup.dt --to cf --output configuration.cf
yellowcode convert backup.dt --to 1cd --output new-base/1Cv8.1CD
```

Каталог `new-base` создайте заранее. Подробнее — [Конвертация](https://yellowcode.dev/guide/convert/).

### Открыть файловую базу, если пароль неизвестен

Закройте базу в 1С и скопируйте её каталог: команда пишет прямо в файл базы.

```sh
yellowcode ib users list base
yellowcode ib users clear-password base Администратор --confirm
```

Подробнее, в том числе для `.dt`, — [FAQ](https://yellowcode.dev/faq/).

### Узнать, какие методы перехватывает расширение

```sh
yellowcode ext intercepts extension.cfe --format text
```

### Получить CF из резервной копии MS SQL Server

Полную несжатую и незашифрованную копию одним файлом Yellowcode читает сам, без SQL Server:

```sh
yellowcode bak convert base.bak --to cf --output base.cf
```

Для сжатой копии нужен SQL Server и `--server`. Какие копии читаются и когда будет предупреждение — [CF, DT и 1CD из копии](https://yellowcode.dev/guide/bak-convert/).

### Выгрузить конфигурацию или базу с сервера 1С

Подключение напрямую к кластеру, как у Конфигуратора; веб-публикация не нужна. `YC_PASSWORD` — переменная окружения с паролем.

```sh
yellowcode remote cf tcp://server/base --user Администратор --password-env YC_PASSWORD --out base.cf
yellowcode remote dt tcp://server/base --user Администратор --password-env YC_PASSWORD --out base.dt
```

Для DT нужно право «Администрирование». При активных сеансах сервер откажет, а на время выгрузки не пустит новые.

### Сохранить отчёт с сервера в CSV

```sh
yellowcode remote report https://server/base --user Администратор --password-env YC_PASSWORD \
  --report Отчет.Остатки --set 'Период=2026-01-01..2026-03-31' --format csv > report.csv
```

Так же работают списки, объекты, формы, печать и журнал регистрации (`remote eventlog`). Подробнее — [Сервер 1С](https://yellowcode.dev/guide/remote/).

### Запустить сервер 1С для тонкого клиента и HTTP-сервисов

Экспериментально: родной тонкий клиент `1cv8c` подключается к Yellowcode по `/WS`, как к `ibsrv`, а на том же порту работают HTTP-сервисы (`/hs`) и веб-сервисы (`/ws`) базы. Запускайте на копии файловой базы:

```sh
yellowcode server base-copy
1cv8c ENTERPRISE /WS"http://127.0.0.1:8314"
```

Подробнее — [Yellowcode как сервер 1С](https://yellowcode.dev/guide/server/).

## Совместимость

Проверенные версии БП, УНФ, ЗУП, ERP, Документооборота и БСП, результаты открытия и известные проблемы — в [матрице совместимости](https://yellowcode.dev/compatibility/).

Справка по команде — `yellowcode <команда> --help`; в конце `yellowcode --help` — коды выхода и переменные окружения.

ИИ-агенту давайте копию базы и `YELLOWCODE_READONLY=1`. [Фрагмент для инструкций агента](https://yellowcode.dev/start/quick-start/#ии-агент) · [llms.txt](https://yellowcode.dev/llms.txt)
