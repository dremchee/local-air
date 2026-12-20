---
layout: page
sidebar: false
aside: false
title: Документация для Qingping CGS1
description: Смотрите показания на экране и с телефона, храните историю на приборе и подключайте пять датчиков к Home Assistant. Аккаунт производителя не нужен.
---

<script setup>
import ManualIndex from "../../.vitepress/theme/ManualIndex.vue"
</script>

<ManualIndex>

**Зачем Local Air** · Без аккаунта производителя и облака. 31 день 15-минутной истории вместо суток. Home Assistant Discovery через ваш MQTT-брокер. Пробная загрузка и автоматический откат. [Сравнение со штатной прошивкой](./compare).

**Перед установкой** · Нужен CGS1 первого поколения с прошивкой `4.1.8_0287` и включённой [отладкой по USB](./install#stock-debug). Поддержка ранних плат с SCD30 экспериментальная. [Запустить Local Air по USB из браузера](./install#browser).

</ManualIndex>
