import type { PanelData } from '../../src/shared/contracts'

export type LiveData = Extract<PanelData, { expired: number }>
export type Post = <T = { ok: true }>(path: string, values: Record<string, unknown>) => Promise<T>
export type Secret = { label: string; value: string }

// Decode the console API's success and localized error responses.
export async function api<T>(path: string, options?: RequestInit): Promise<T> {
  const response = await fetch(path, options)
  const data = await response.json()
  if (!response.ok) throw new Error(data.error)
  return data
}
