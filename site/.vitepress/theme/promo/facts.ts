// First-generation CGS1, measured unit in HARDWARE.md. Board callouts describe
// the system, not the locations of individual chips on the illustrative PCB.
export function hardwareFacts(t: (en: string, ru: string) => string) {
  return [
    {
      part: 'LCD_•_Local_Air',
      title: t('3.1″ LCD', 'LCD 3,1″'),
      detail: t('518,400 pixels on the touchscreen', '518 400 пикселей на сенсорном экране'),
      side: 'left', level: .35, range: [.16, 2.25], mobile: [.22, 1.24],
    },
    {
      part: 'Backplane',
      title: 'RK3128',
      detail: t('Four Cortex-A7 cores, up to 1.32 GHz', '4 ядра Cortex-A7 с частотой до 1,32 ГГц'),
      side: 'right', level: .61, range: [.88, 2.53], mobile: [1.24, 2.42],
    },
    {
      part: 'Contact',
      title: 'USB-C',
      detail: t('Charging and ADB access', 'Зарядка и доступ по ADB'),
      side: 'left', level: .638, range: [2.39, 3.43], mobile: [2.42, 3.16],
    },
    {
      part: 'Key_cap',
      title: t('Power key', 'Питание'),
      detail: t('The RK816 handles the power key and keeps time', 'Контроллер RK816 отвечает за кнопку питания и часы'),
      side: 'right', level: .315, range: [2.57, 3.94], mobile: [3.16, 4.02],
    },
    {
      part: 'Ambient_light_sensor',
      title: 'I²C 3 · 0x23',
      detail: t('Ambient light sensor for automatic brightness', 'Датчик света для автояркости'),
      side: 'left', level: .315, range: [3.97, 5.91], mobile: [4.02, 4.82],
    },
    {
      part: 'Backplane',
      title: t('256 MiB NAND', '256 МиБ NAND'),
      detail: t('112 MiB for apps, settings and history', '112 МиБ для программ, настроек и истории'),
      side: 'right', level: .61, range: [4.38, 5.71], mobile: [4.82, 5.67],
    },
  ] as const
}
