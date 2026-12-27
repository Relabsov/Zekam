<div align="center">

<img src="docs/banner-ru.png" alt="Zekam — Смартфон как веб-камера 1080p 60 FPS" width="100%" />

# Zekam

**Превращает любой Android-смартфон в сверхплавную веб-камеру 1080p 60 FPS для Discord, OBS, Telegram и Zoom.**

*Бесплатно • Open-Source • Без водяных знаков • Material You • Rust + Tauri и Jetpack Compose*

[![Сайт](https://img.shields.io/badge/Сайт-zekam.relabsov.ru-B7F397?style=for-the-badge&logo=googlechrome&logoColor=0F3004&labelColor=171F15)](https://zekam.relabsov.ru)
[![Релиз](https://img.shields.io/github/v/release/Relabsov/Zekam?style=for-the-badge&color=B7F397&labelColor=171F15)](https://github.com/Relabsov/Zekam/releases/latest)
[![Лицензия](https://img.shields.io/badge/Лицензия-MIT-A2E8D6?style=for-the-badge&labelColor=171F15)](LICENSE)

[English (README.md)](README.md) · **Русский** · [История обновлений](https://zekam.relabsov.ru/changelog)

</div>

---

## Почему Zekam?

Большинство аналогов (DroidCam, Iriun, Camo) прячут **1080p 60 FPS** за платной подпиской, лепят водяные знаки или грузят процессор на 15–25% во время игр. **Zekam** даёт честный поток **1080p 60 FPS (11 Мбит/с H.264 High Profile)**, встроенную нейросетевую вырезку фона и интеграцию с Discord — **полностью бесплатно и с открытым исходным кодом**.

| Функция | **Zekam** | DroidCam (Free) | Iriun (Free) | Camo (Free) |
| :--- | :---: | :---: | :---: | :---: |
| **1080p @ 60 FPS** | Бесплатно | Платно | 30 FPS / Платно | Платно |
| **Без водяных знаков** | Да | Да (480p) | Водяной знак | Водяной знак |
| **Переключение линз (`0.6× / 1× / 2× / 3×`)** | Да | Платно | Нет | Платно |
| **AI-размытие и замена фона (RVM 16:9)** | Встроено | Нет | Платно | Платно |
| **Свободная трансформация картинок (как в PS)** | Встроено | Нет | Нет | Нет |
| **Discord 1080p60 + Soundboard FX + пульт** | Встроено | Нет | Нет | Нет |
| **Нагрузка CPU в простое / трее** | **~0.08% CPU** | ~2–5% | ~3–6% | ~4–8% |
| **Автообновление в 1 клик (ПК + Android)** | Да | Вручную | Вручную | Да |
| **Открытый код** | **MIT** | Закрытый | Закрытый | Закрытый |

---

## Главные возможности

- **1080p 60 FPS по USB (~35 мс) и Wi-Fi:** автопоиск смартфона в локальной сети, Wi-Fi Low-Latency Lock, переключение модулей (`0.6× / 1× / 2× / 3×` и фронталка), плавный зум, фонарик, экспозиция и работа при выключенном экране.
- **AI-студия внутри приложения:** нейросеть **Robust Video Matting 16:9** (ровные края волос и рук без хромакея), размытие фона, картинка позади тебя, стикеры поверх, редактор свободной трансформации, пресеты и стоп-кадр (`F`).
- **Единый плагин BetterDiscord (`ZekamDiscord`):** ставится в 1 клик из настроек Zekam — включает 1080p 60 FPS в звонках Discord, добавляет **14 мем-анимаций на звуки Soundboard** и встраивает зелёную панель управления Zekam прямо в бар звонка Discord.
- **Ультра-лёгкий Rust-движок:** аппаратный декодер D3D11VA, пул 6 МБ буферов без аллокаций, адаптивное превью (24 FPS в фокусе → 2 FPS за игрой → 0 FPS в трее при 60 FPS в вебке), `~0.08% CPU` и `~6 МБ Working Set` в трее.
- **Полная поддержка RU / EN** на ПК, Android и сайте + автообновление в 1 клик.

---

## Скачать

Актуальные файлы в разделе [**GitHub Releases**](https://github.com/Relabsov/Zekam/releases/latest) или на [**zekam.relabsov.ru**](https://zekam.relabsov.ru/#download):

- **`Zekam-Setup.exe`** — полный установщик для Windows 10/11 (драйвер камеры, ADB, ONNX Runtime, RVM-модель и плагин BetterDiscord внутри).
- **`Zekam.apk`** — подписанный APK для Android 8.0+.
- **`Zekam-Debug.apk`** — диагностическая сборка для сбора логов камеры на редких смартфонах.
- **`ZekamDiscord.plugin.js`** — плагин для BetterDiscord (также ставится кнопкой в настройках Zekam).

---

## Быстрый старт

1. **Android:** установи `Zekam.apk`, выдай доступ к камере и нажми **«Запустить»**. *(Для USB включи «Отладку по USB» в меню разработчика.)*
2. **Windows:** установи `Zekam-Setup.exe`, открой **Zekam**, выбери **USB** (`↻` → выбери смартфон) или **Wi-Fi** (найдётся сам) и жми **«Подключить»**.
3. **Discord / OBS / Telegram:** нажми **«Включить вебку»** внизу и выбери камеру **Zekam**.

---

## Честно о разработке и проверенных устройствах

- **Написано с помощью ИИ:** хотим быть максимально честными — весь проект **Zekam** (ПК-клиент, Android-приложение, плагин BetterDiscord, установщик и сайт) написан с помощью **Gemini Neon (Antigravity)**.
- **Проверенные устройства:** на данный момент приложение реально протестировано **только на OnePlus 12 и Xiaomi 14T**.
- **Открыты к расширению списка:** если вы запустили Zekam на другом смартфоне — напишите, как всё работает (или приложите лог из `Zekam-Debug.apk`, если есть нюансы с линзами/FPS) в [**GitHub Issues**](https://github.com/Relabsov/Zekam/issues) или в форму на [**zekam.relabsov.ru/#report**](https://zekam.relabsov.ru/#report), и мы добавим ваше устройство в список проверенных.

---

## Обратная связь

Нашли баг или хотите предложить фичу? Напишите через форму на [**zekam.relabsov.ru/#report**](https://zekam.relabsov.ru/#report) (сообщение сразу приходит разработчику в Telegram) или откройте [**GitHub Issue**](https://github.com/Relabsov/Zekam/issues).

## Лицензия

Проект распространяется под лицензией [MIT](LICENSE). Автор — **Relabsov**.
