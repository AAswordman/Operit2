import type { Request, Response } from 'express'
import { z } from 'zod'
import type { Account } from '../shared/contracts.ts'

export type Session = { id: string; csrf: string; account: string | null; expires: number }
export type Context = { session?: Session; account?: Account; cookie?: string }
export type PanelResponse = Response<unknown, Context>

export class HttpError extends Error {
  readonly status: number
  // Attach the HTTP status to a user-facing validation or authorization failure.
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

// Reject a request at the HTTP boundary with a localized message.
export function requireValue<T>(value: T, status: number, message: string): asserts value {
  if (!value) throw new HttpError(status, message)
}

// Parse a browser or node request against its wire schema.
export function body<T>(req: Request, schema: z.ZodType<T>, message = '请求参数无效') {
  const parsed = schema.safeParse(req.body)
  if (!parsed.success) throw new HttpError(400, message)
  return parsed.data
}

// Require the current session to have an account with the requested role.
export function authorize(res: PanelResponse, admin = false) {
  const account = res.locals.account
  requireValue(account, 401, '请重新登录')
  requireValue(!admin || account.admin, 403, '需要管理员权限')
  return account
}

// Return Unix time in seconds for sessions and heartbeat records.
export function now() { return Math.floor(Date.now() / 1000) }
