# Обновление прошивки PapyriX на Xteink X4 Pro по USB

Процедура обновляет только приложение (слот `app0`, адрес `0x10000`). Загрузчик, таблица разделов, настройки (NVS), внутренняя ФС и SD-карта не затрагиваются.

Проверено 2026-12-11: обновление 1.33.0 → 1.38.2, esptool 5.7.0, macOS.

> **Важно.** Образ должен соответствовать плате. Образ для другой платы может пройти проверки и повредить устройство. X4 Pro и X4 v2 Classic оба на ESP32-S3 и имеют одинаковый USB-идентификатор, но их образы не взаимозаменяемы.

| Модель | MCU | Файл релиза |
| --- | --- | --- |
| Xteink X3 / X4 | ESP32-C3 | `papyrix-xteink-c3.bin` |
| Xteink X4 Pro | ESP32-S3 | `papyrix-x4pro.bin` |
| Xteink X4 v2 Classic | ESP32-S3 | `papyrix-x4c.bin` |

Ниже команды для X4 Pro. Для других моделей меняются файл образа и `--chip`.

## Что нужно

- USB-кабель с передачей данных, устройство с разблокированным USB.
- `uv` (esptool запускается через `uvx`, версия 5.4 или новее) и `gh`.
- Закрыть все serial-мониторы, занимающие порт.

## 1. Узнать текущую версию и порт

Версия видна в **Settings → System Info**. Если на устройстве запущен веб-сервер:

```sh
curl -s http://<ip-устройства>/api/status
```

Порт устройства (Espressif `303A:1001`, «USB JTAG/serial debug unit»):

```sh
ls /dev/cu.usbmodem*
```

Далее порт — `/dev/cu.usbmodem101`.

## 2. Скачать релиз и проверить контрольную сумму

```sh
mkdir fw && cd fw
gh release list -R bigbag/papyrix-reader -L 5
gh release download v1.38.2 -R bigbag/papyrix-reader -p manifest.json -p papyrix-x4pro.bin
shasum -a 256 papyrix-x4pro.bin
```

Хеш должен совпасть с полем `sha256` для `papyrix-x4pro.bin` в `manifest.json`.

## 3. Проверить устройство (только чтение)

Эти команды перезагружают устройство в режим загрузчика; запущенный веб-сервер остановится.

```sh
P=/dev/cu.usbmodem101

# Чип: должен быть ESP32-S3, flash 16MB
uvx 'esptool>=5.4' --port $P --after no-reset flash-id

# Таблица разделов и состояние OTA
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0x8000 0x1000 pt.bin
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0xe000 0x2000 otadata.bin
xxd otadata.bin | head -2
```

Условия для продолжения:

- **Чип** — ESP32-S3 (для X4 Pro; со встроенной PSRAM 8MB).
- **Таблица разделов** — штатная: `app0` по `0x10000` размером `0x640000`, `app1` по `0x650000`.
- **Активный слот — `app0`.** В `otadata.bin` две записи (смещения `0x0000` и `0x1000`), первые 4 байта каждой — порядковый номер (little-endian), `ffffffff` — запись пуста. Активна запись с бо́льшим номером `N`; слот = `(N − 1) mod 2`. Пример: первая запись `01000000`, вторая пуста → `N = 1` → `app0`.

Если активен `app1`, запись в `0x10000` ничего не изменит — в этом случае обновлять через SD/веб-сервер (см. ниже).

## 4. Сделать резервную копию текущего приложения

```sh
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0x10000 0x640000 x4pro-app0-backup.bin
```

Дополнительно можно убедиться, что текущая прошивка — сборка для той же платы:

```sh
strings -n 5 x4pro-app0-backup.bin | grep -iE 'x4pro|x4c|xteink_c3' | sort -u
```

## 5. Записать прошивку

```sh
uvx 'esptool>=5.4' --chip esp32s3 --port $P --baud 460800 \
  write-flash -z 0x10000 papyrix-x4pro.bin
```

Ожидаемый конец вывода: `Hash of data verified.` и `Hard resetting via RTS pin...`. Запись занимает около 20 секунд. Удерживать Power на X4 Pro не потребовалось.

Не отключать кабель и питание во время записи.

## 6. Проверить результат

Устройство перезагружается само. Проверить версию в **Settings → System Info**. Веб-сервер после перезагрузки сам не запускается.

## Откат

Записать резервную копию обратно:

```sh
uvx 'esptool>=5.4' --chip esp32s3 --port $P --baud 460800 \
  write-flash -z 0x10000 x4pro-app0-backup.bin
```

Копия 1.33.0 от 2026-12-11 лежит в `../backup/x4pro-app0-1.33.0.bin` (вне репозитория).

## Альтернатива: обновление через веб-сервер или SD

Не требует USB и работает при любом активном слоте; встроенный апдейтер сам проверяет образ.

1. Загрузить образ на вкладке **Firmware** веб-интерфейса устройства, либо скопировать его в корень SD-карты как `/firmware.bin`.
2. На устройстве: **Settings → Firmware Update → Run**.
3. Дождаться перезагрузки. Не выключать устройство и не вынимать SD-карту во время обновления.

## Ссылки

- Прошивка: <https://github.com/bigbag/papyrix-reader> (`README.md`, `docs/user_guide.md`, `docs/device-support-matrix.md`, `docs/x4pro-specifications.md`)
- Флешер для первой установки: <https://github.com/bigbag/papyrix-flasher>
