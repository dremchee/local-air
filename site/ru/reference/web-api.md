---
title: Аутентификация и чтение веб-API
description: HTTP-запросы, веб-сеансы, маршруты чтения, примеры в консоли браузера и потоки SSE.
---

[← HTTP API](../reference.md)

# Аутентификация и чтение веб-API {#web-api-authentication}

На LCD включите [веб-доступ](../web.md) и используйте показанный частный IPv4-адрес. HTTP не шифрует трафик, поэтому пользуйтесь доверенной локальной сетью. Храните cookie и пароли приватно.

Веб-API принимает HTTP/1.1 на порту 80. Заголовок `Host` должен совпадать с адресом сервера. Команды POST с JSON требуют точного `Origin: http://<IPv4-прибора>` без завершающего слеша, `Content-Type: application/json` и `Content-Length` в байтах.

GET отправляется без тела. Обычное тело JSON ограничено 4096 байтами, заголовки — 8192 байтами и 48 полями. Повторяющиеся заголовки и `Transfer-Encoding` отклоняются. Для загрузки файлов обслуживания предусмотрены отдельный MIME-тип и [большие пределы размера](./maintenance.md#maintenance-and-updates).

| Метод | Маршрут | Назначение |
| --- | --- | --- |
| GET | `/api/session` | Публичная проверка сеанса, поля `signed_in`, `locale`, `initial` |
| GET | `/api/locale` | Публичные переводы и справочники настроек |
| POST | `/api/login` | JSON с `username` и `password`, выдаёт сеансовую cookie |
| POST | `/api/logout` | Пустой объект JSON, завершает текущий сеанс |
| POST | `/api/password` | JSON с `current` и новым `password`, завершает все сеансы |

Публичную проверку сеанса можно выполнить с компьютера в той же сети. Подставьте вместо примерного адреса текущий IPv4 с экрана CGS1. Запрос не требует пароля и не создаёт сеанс.

```sh
curl --http1.1 -fsS --noproxy '*' http://192.168.1.42/api/session
```

При стандартном пароле вход необходимо подтвердить на CGS1 в течение 45 секунд. Новый пользовательский пароль отличается от прежнего, содержит минимум 10 символов и максимум 128 байт.

Панель выдаёт cookie `cgs1` с `HttpOnly`, `SameSite=Strict` и `Path=/`. Сеансы находятся в памяти. Максимум четыре, при пятом старейший удаляется. Срок — 12 часов без активности или семь дней с начала. Выход завершает текущий сеанс. Смена пароля, выключение веб-службы, изменение её IP или перезапуск панели завершает все сеансы.

При сбое запроса см. [ошибки веб-API](./maintenance.md#web-api-errors).

## Чтение веб-API {#read-only-web-endpoints}

Следующие запросы требуют действующего сеанса.

| GET | Ответ |
| --- | --- |
| `/api/settings` | Настройки дисплея, региона, датчиков, погоды, времени и MQTT с объектом `info` |
| `/api/info` | Идентификаторы сборок, данные диагностики, текущие операции и сведения о приборе |
| `/api/samples` | Язык, показания для сводки и исходные диагностические пробы |
| `/api/status` | Подключение MQTT, ревизия и возможности службы |
| `/api/history/24h/co2` | Пример суточного графика, 96 четвертьчасовых слотов |
| `/api/history/30d/co2` | Пример месячного графика, 30 дневных слотов |
| `/api/events/status` | Поток SSE статуса MQTT |
| `/api/events/samples` | Поток SSE показаний |
| `/api/maintenance` | Состояние OTA, диагностика и возможность резервной копии |
| `/api/backup` | Загружаемый файл JSON с резервной копией |

Допустимые ключи графика — `pm25`, `tvoc`, `co2`, `humidity`, `temperature`. В веб-API параметры истории не принимаются. Панель сама рассчитывает календарные границы. Ответ содержит `window`, `sensor`, `unit`, `next_ms` и `slots`. Слот состоит из двух строк с подписями даты/времени и нуля, одной или двух точек. Каждая точка содержит форматированное значение, относительную высоту от 0 до 1000 и цвет. При ожидании архива вернётся `{"pending":true}`; повторите чтение позже.

Ответ `/api/status` содержит состояние брокера в `connected`, применение профиля в `pending` / `error`, ревизию профиля `revision` как строку или null, возможности `report` и `qingping`. Служебный токен отправки и сохранённый пароль MQTT веб-сервер не передаёт.

### Примеры в консоли браузера {#browser-console-examples}

После обычного входа разработчик может читать API того же сайта через консоль разработчика. Браузер автоматически применяет cookie действующего сеанса. Пример выводит выбранные публичные поля без паролей и cookie.

```js
const read = async (path) => {
  const response = await fetch(path, { cache: 'no-store' })
  if (!response.ok) throw new Error(`HTTP ${response.status}`)
  return response.json()
}

const info = await read('/api/info')
console.log({ version: info.panelVersion, builds: info.versions, trial: info.trial })

const samples = await read('/api/samples')
console.table(samples.readings)

const status = await read('/api/status')
console.log({ connected: status.connected, revision: status.revision, pending: status.pending })

const maintenance = await read('/api/maintenance')
console.log({ ota: maintenance.ota.state, diagnostics: maintenance.diagnostics })
```

Для наблюдения за потоком статуса можно открыть SSE и закрыть после использования.

```js
const events = new EventSource('/api/events/status')
events.onmessage = ({ data }) => {
  const { connected, pending } = JSON.parse(data)
  console.log({ connected, pending })
}
setTimeout(() => events.close(), 30_000)
```

Сервер передаёт первый снимок и проверяет изменения примерно раз в пять секунд. При отсутствии изменений примерно раз в 15 секунд приходит `ping`. Одновременно допускаются два потока SSE. При недоступности используйте соответствующий GET примерно раз в 15 секунд.
