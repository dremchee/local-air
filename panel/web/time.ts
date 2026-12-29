const two = (n: number) => String(n).padStart(2, '0');
export const timeString = (n: number) => two(Math.floor(n / 60)) + ':' + two(n % 60);
export const minutes = (text: string) => Number(text.slice(0, 2)) * 60 + Number(text.slice(3));
