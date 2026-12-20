import wordmark from '@panel/assets/local-air.svg?raw'

// Keep each letter's inner contours with its outline.
const parts = wordmark.match(/\bd="([^"]+)"/)![1].match(/M[^Z]+Z/g) ?? []
const offsets = [-4, -3, -2, -1, 0, 2, 3, 4]
export const letters = [[0], [1, 2], [3], [4, 5], [6], [7, 8], [9], [10, 11]].map((indices, i) => ({
  d: indices.map(index => parts[index]).join(''),
  shift: offsets[i] * 27.5 + 'px',
}))
