// First-generation CGS1, measured unit in HARDWARE.md. Board callouts describe
// the system, not the locations of individual chips on the illustrative PCB.
export const hardwareFacts = [
  {
    id: 'display', part: 'LCD_•_Local_Air',
    side: 'left', level: .35, range: [.16, 2.25], mobile: [.22, 1.24],
  },
  {
    id: 'processor', part: 'Backplane',
    side: 'right', level: .61, range: [.88, 2.53], mobile: [1.24, 2.42],
  },
  {
    id: 'usb', part: 'Contact',
    side: 'left', level: .638, range: [2.39, 3.43], mobile: [2.42, 3.16],
  },
  {
    id: 'power', part: 'Key_cap',
    side: 'right', level: .26, range: [2.57, 3.94], mobile: [3.16, 4.02],
  },
  {
    id: 'light', part: 'Ambient_light_sensor',
    side: 'left', level: .315, range: [3.97, 5.91], mobile: [4.02, 4.82],
  },
  {
    id: 'storage', part: 'Backplane',
    side: 'right', level: .61, range: [4.38, 5.71], mobile: [4.82, 5.67],
  },
] as const
