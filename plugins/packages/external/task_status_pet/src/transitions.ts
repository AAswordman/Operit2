export const EXITS = {
  idle: { clip: "wake", period: 16000, start: 2625, end: 14500, duration: 458 },
  approval: { clip: "lower", period: 8000, start: 333, end: 7625, duration: 292 },
  error: { clip: "retry", period: 6000, start: 333, end: 5625, duration: 292 },
  completed: { clip: "settle", period: 3000, start: 500, end: 2417, duration: 250 },
} as const;
