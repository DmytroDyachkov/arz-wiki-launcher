# arz-wiki launcher

Кастомный лаунчер Arizona RP для Windows от сайта [arz-wiki.com](https://arz-wiki.com/). Открытый исходный код, лицензия MIT.

> Лаунчер не связан с Arizona Games и не заменяет официальный. Файлы игры скачиваются только с официального CDN Arizona RP.

![Главная](docs/screenshot-play.png)

**[Скачать последнюю версию](https://github.com/DmytroDyachkov/arz-wiki-launcher/releases/latest)** — один файл `arz-wiki-launcher.exe`, установка не нужна. Windows 10/11.

Windows может показать предупреждение SmartScreen: у exe нет платного сертификата издателя. Нажмите «Подробнее» → «Выполнить в любом случае» или соберите лаунчер сами из этого кода.

## Что умеет
- Список серверов: логотип, онлайн, пинг, избранное, метки акций (x2/x4 PayDay, x2 донат).
- Несколько аккаунтов с заметками. Пароли хранит только Диспетчер учётных данных Windows.
- Запуск игры с нужными ключами, закрытие зависшей игры, мини-режим с выбором сервера и сборки.
- Проверка файлов игры по MD5 и докачка изменённых с официального CDN.
- Официальные новости Arizona RP, свежие статьи и скрипты arz-wiki.com.
- График онлайна за сутки, таймер до PayDay, время в игре.
- Сборки: несколько папок с игрой (зимняя, летняя), переключение в один клик, обновление всех сразу.
- Проверка Lua-скриптов каждой сборки: для каких на arz-wiki.com вышла версия новее.
- Форк сборки: копия папки игры одной кнопкой, кнопка быстрого открытия папки moonloader.
- Скрипты: «Обновить» ставит скачанную с сайта версию (старая уходит в `moonloader\arz-wiki-backup`), выключатель отключает скрипт без удаления.
- Раздел «Инструменты»: калькуляторы и таблицы arz-wiki.com, проверка «Игра не запускается?».
- Вкладка «Галерея»: скриншоты из игры.
- Уведомление Windows о x2 и x4 PayDay на выбранном сервере (по желанию).
- Напоминание Windows за 5 минут до PayDay (по желанию, изначально выключено).
- Автообновление с проверкой цифровой подписи, его можно выключить.

| Серверы | Аккаунты |
|---|---|
| ![Серверы](docs/screenshot-servers.png) | ![Аккаунты](docs/screenshot-accounts.png) |

| Сборки и форк | Скрипты |
|---|---|
| ![Сборки](docs/screenshot-builds.png) | ![Скрипты](docs/screenshot-scripts.png) |

![Инструменты](docs/screenshot-tools.png)

## Сборка
Нужны [Rust](https://rustup.rs/), Node.js 20+ и Visual Studio Build Tools с C++ и Windows SDK.

```bash
npm install
npx tauri build --no-bundle   # → src-tauri/target/release/arz-wiki-launcher.exe
npx tauri dev                 # разработка
```

Тесты: `cd src-tauri && cargo test --release --lib`. Часть тестов ходит в сеть. Сверка файлов игры включается переменной `ARZ_TEST_GAME_DIR=<папка с gta_sa.exe>`.

## Устройство
| Файл | Что делает |
|---|---|
| `src/` | интерфейс на HTML/CSS/JS без сборщика |
| `src-tauri/src/servers.rs` | список серверов, логотипы, акции, пинг |
| `src-tauri/src/launch.rs` | ключи запуска, реестр SA-MP, закрытие игры |
| `src-tauri/src/updater.rs` | проверка и докачка файлов игры |
| `src-tauri/src/credentials.rs` | пароли в Диспетчере учётных данных Windows |
| `src-tauri/src/news.rs` | статьи arz-wiki.com, официальные новости, баннер |
| `src-tauri/src/extras.rs` | форк сборки, установка и отключение скриптов, диагностика, скриншоты |
| `src-tauri/src/scripts.rs` | сверка скриптов moonloader с каталогом сайта |
| `src-tauri/src/self_update.rs` | автообновление, подпись ed25519 |
| `src-tauri/examples/sign.rs` | подпись релиза |
| `docs/site/arz-launcher-feed.php` | эндпоинт ленты для WordPress (необязателен) |

Ключи запуска: `--mini` / `--full`, `--tab servers|news|official|accounts|files|settings`, `--update` — тихо обновиться.
Для проверки переменные `ARZ_LAUNCHER_SERVERS`, `ARZ_LAUNCHER_FEED`, `ARZ_LAUNCHER_BANNER`, `ARZ_LAUNCHER_UPDATE` подменяют адреса, `ARZ_LAUNCHER_CONFIG` — папку настроек.

## Баннер
Блок в правой панели берёт список из файла [`banner.json`](banner.json) в ветке `main`, новая версия лаунчера для смены баннера не нужна.
Поля: `image` — картинка 600×220 (https), `url` — ссылка (https), `title` и `text` — если картинки нет, `ad: true` — пометка «реклама», `off: true` — выключить. Несколько баннеров сменяются раз в 20 секунд.

## Выпуск версии
1. Поднять версию в `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` и собрать.
2. `cargo run --release --example sign -- sign <файл ключа> <exe> <версия> <ссылка на exe в релизе> "<что нового>" > update.json`
3. Создать релиз `v<версия>` и приложить `arz-wiki-launcher.exe` и `update.json`.

Лаунчер ставит обновление, только если сошлись SHA-256 и подпись. Закрытый ключ хранится у автора и в репозиторий не попадает.

Логотип arz-wiki.com и товарные знаки Arizona RP лицензия MIT не покрывает.
