# Local Air

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

CGS1 owners want to decide whether to switch from the stock software. Home Assistant users need reliable local sensor integration. Developers need an API, local tools, and build instructions. Each has a dedicated page beside the bilingual documentation.

## Product Purpose

Local Air runs on the existing Qingping CGS1. It lets owners read indoor measurements, manage their monitor on the LAN and connect their own MQTT broker without a vendor account. The site helps visitors compare the alternatives, check compatibility and follow a reversible first boot.

## Capabilities and Constraints

The preview targets the first revision with Senseair S8 and 4.1.8_0287. First installation requires USB and existing root ADB access. It changes user-space startup and keeps the stock application, kernel and sensors in place. Manufacturer integrations are unavailable during Local Air operation. The web panel and MQTT require a trusted network. Weather and time services can use the internet.

## Evidence on Hand

The English and Russian guides in site/, docs/LOCAL_AIR.md and station/docs/MATRIX.md document the comparison. Product renders use the Local Air preview with simulated readings. The independent project makes no claim of better measurement accuracy.
