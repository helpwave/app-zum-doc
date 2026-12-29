import type { AppointmentRequestStatus } from './enums/appointmentRequestStatus'
import { isOpenAppointmentStatus } from './enums/appointmentRequestStatus'

export const appointmentSlotDurationMs = 30 * 60 * 1000
export const appointmentResponseDeadlineMs = 7 * 24 * 60 * 60 * 1000
export const appointmentOfferDeadlineMs = 48 * 60 * 60 * 1000
export const appointmentCloseDeadlineMs = 7 * 24 * 60 * 60 * 1000

export type AppointmentActor = 'patient' | 'practice' | 'timer'

export type AppointmentWindow = {
  from: string,
  to: string,
}

export type AppointmentPick = {
  token: string,
  from: string,
  to: string,
}

export type AppointmentOfferSlot = {
  id: string,
  from: string,
  to: string,
  with?: string,
}

export type AppointmentCommand =
  | {
    t: 'appt.request',
    reason: string,
    kind: string,
    windows?: AppointmentWindow[],
    pick?: AppointmentPick,
    unit?: string,
  }
  | {
    t: 'appt.offer',
    slots: AppointmentOfferSlot[],
    exp?: number,
    replaces?: boolean,
    note?: string,
  }
  | { t: 'appt.accept', slot: string }
  | { t: 'appt.reject', windows?: AppointmentWindow[], note?: string }
  | { t: 'appt.confirm', slot: AppointmentOfferSlot, note?: string }
  | { t: 'appt.decline', code: string, text: string }
  | { t: 'appt.reschedule', reason: string, windows?: AppointmentWindow[] }
  | { t: 'appt.cancel', reason?: string }
  | { t: 'appt.remind', note?: string }
  | { t: 'appt.elapse' }
  | { t: 'appt.complete' }
  | { t: 'appt.no_show' }
  | { t: 'appt.close' }
  | { t: 'appt.expire' }
  | { t: 'appt.conflict', reason: string }

export type AppointmentSlotRecord = {
  id: string,
  start: number,
  duration: number | null,
}

export type AppointmentCase = {
  id: string,
  groupId: string,
  requestSequenceNumber: number,
  status: AppointmentRequestStatus | null,
  appointmentSlotId: string | null,
  slots: AppointmentSlotRecord[],
  offerExpiresAt: number | null,
  lastEventAt: number,
  elapsedAt: number | null,
}

export type AppointmentGuardContext = {
  now: number,
  slotFree: (start: number, duration: number | null, ignoreRequestId: string) => boolean,
}

export type AppointmentApplyResult =
  | { ok: true, next: AppointmentCase, command: AppointmentCommand }
  | { ok: false, reason: string }

export type RequestMessageEnvelope = {
  requestType: 'appointment' | 'prescription' | 'transfer_refferal',
  requestId: string,
  requestSequenceNumber: number,
  command: AppointmentCommand,
}

const appointmentCommandTypes = new Set([
  'appt.request',
  'appt.offer',
  'appt.accept',
  'appt.reject',
  'appt.confirm',
  'appt.decline',
  'appt.reschedule',
  'appt.cancel',
  'appt.remind',
  'appt.elapse',
  'appt.complete',
  'appt.no_show',
  'appt.close',
  'appt.expire',
  'appt.conflict',
])

export function isAppointmentCommand(value: unknown): value is AppointmentCommand {
  if (value == null || typeof value !== 'object') {
    return false
  }
  const command = value as { t?: unknown }
  return typeof command.t === 'string' && appointmentCommandTypes.has(command.t)
}

export function emptyAppointmentCase(
  id: string,
  groupId: string
): AppointmentCase {
  return {
    id,
    groupId,
    requestSequenceNumber: 0,
    status: null,
    appointmentSlotId: null,
    slots: [],
    offerExpiresAt: null,
    lastEventAt: 0,
    elapsedAt: null,
  }
}

export function parseAppointmentInstant(value: string): number | null {
  const parsed = Date.parse(normalizeAppointmentInstant(value))
  return Number.isNaN(parsed) ? null : parsed
}

function normalizeAppointmentInstant(value: string): string {
  const match = value.match(/^(\d{4}-\d{2}-\d{2})T(\d{1,2}):(\d{2})(?::(\d{2}))?(.*)$/)
  if (match == null) {
    return value
  }
  const hours = match[2].padStart(2, '0')
  const seconds = (match[4] ?? '00').padStart(2, '0')
  return `${match[1]}T${hours}:${match[3]}:${seconds}${match[5] ?? ''}`
}

export function slotFromRange(
  id: string,
  from: string,
  to: string
): AppointmentSlotRecord | null {
  const start = parseAppointmentInstant(from)
  const end = parseAppointmentInstant(to)
  if (start == null || end == null || end < start) {
    return null
  }
  return {
    id,
    start,
    duration: end === start ? appointmentSlotDurationMs : end - start,
  }
}

export function confirmedSlot(
  current: AppointmentCase
): AppointmentSlotRecord | null {
  if (current.appointmentSlotId == null) {
    return null
  }
  return current.slots.find((slot) => slot.id === current.appointmentSlotId) ?? null
}

export function hasConfirmedSlot(current: AppointmentCase): boolean {
  return confirmedSlot(current) != null
}

export function slotEnd(slot: AppointmentSlotRecord): number {
  return slot.start + (slot.duration ?? appointmentSlotDurationMs)
}

export function canSendAppointmentSequence(
  current: AppointmentCase | null,
  requestSequenceNumber: number,
  command: AppointmentCommand
): boolean {
  if (current == null) {
    return requestSequenceNumber === 0 && (command.t === 'appt.request' || command.t === 'appt.offer' || command.t === 'appt.confirm')
  }
  if (requestSequenceNumber === current.requestSequenceNumber) {
    return true
  }
  return command.t === 'appt.cancel' && isOpenAppointmentStatus(current.status ?? 'closed')
}

export function applyAppointmentCommand(
  current: AppointmentCase,
  command: AppointmentCommand,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (command.t === 'appt.conflict') {
    return { ok: false, reason: command.reason }
  }
  if (current.status != null && !isOpenAppointmentStatus(current.status) && command.t !== 'appt.remind') {
    return { ok: false, reason: 'case is closed' }
  }

  if (command.t === 'appt.request') {
    return applyRequest(current, command, actor, guards)
  }
  if (command.t === 'appt.offer') {
    return applyOffer(current, command, actor, guards)
  }
  if (command.t === 'appt.accept') {
    return applyAccept(current, command, actor, guards)
  }
  if (command.t === 'appt.reject') {
    return applyReject(current, command, actor, guards)
  }
  if (command.t === 'appt.confirm') {
    return applyConfirm(current, command, actor, guards)
  }
  if (command.t === 'appt.decline') {
    return applyDecline(current, command, actor, guards)
  }
  if (command.t === 'appt.reschedule') {
    return applyReschedule(current, command, actor, guards)
  }
  if (command.t === 'appt.cancel') {
    return applyCancel(current, command, actor, guards)
  }
  if (command.t === 'appt.remind') {
    return applyRemind(current, command, actor, guards)
  }
  if (command.t === 'appt.elapse') {
    return applyElapse(current, actor, guards)
  }
  if (command.t === 'appt.complete') {
    return applyComplete(current, actor, guards)
  }
  if (command.t === 'appt.no_show') {
    return applyNoShow(current, actor, guards)
  }
  if (command.t === 'appt.close') {
    return applyClose(current, actor, guards)
  }
  return applyExpire(current, actor, guards)
}

export function dueAppointmentTimer(
  current: AppointmentCase,
  now: number
): AppointmentCommand | null {
  if (current.status == null || !isOpenAppointmentStatus(current.status)) {
    return null
  }
  const slot = confirmedSlot(current)
  if (
    (current.status === 'confirmed' || current.status === 'reschedule_requested')
    && slot != null
    && now >= slotEnd(slot)
  ) {
    return { t: 'appt.elapse' }
  }
  if (current.status === 'offered' && hasConfirmedSlot(current) && slot != null && now >= slotEnd(slot)) {
    return { t: 'appt.elapse' }
  }
  if (current.status === 'elapsed') {
    const elapsedAt = current.elapsedAt ?? current.lastEventAt
    if (now >= elapsedAt + appointmentCloseDeadlineMs) {
      return { t: 'appt.close' }
    }
    return null
  }
  if (current.status === 'requested' && now >= current.lastEventAt + appointmentResponseDeadlineMs) {
    return { t: 'appt.expire' }
  }
  if (current.status === 'reschedule_requested' && now >= current.lastEventAt + appointmentResponseDeadlineMs) {
    return { t: 'appt.expire' }
  }
  if (current.status === 'offered') {
    const expiresAt = current.offerExpiresAt ?? current.lastEventAt + appointmentOfferDeadlineMs
    if (now >= expiresAt) {
      return { t: 'appt.expire' }
    }
  }
  return null
}

function applyRequest(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.request' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'patient' || current.status != null) {
    return { ok: false, reason: 'request is not allowed' }
  }
  if (command.pick != null) {
    const slot = slotFromRange(command.pick.token, command.pick.from, command.pick.to)
    if (slot == null || !guards.slotFree(slot.start, slot.duration, current.id)) {
      return { ok: false, reason: 'picked slot is not available' }
    }
    return accept(current, command, 'requested', [slot], null, guards.now)
  }
  const windows = slotsFromWindows(command.windows ?? [])
  return accept(current, command, 'requested', windows, null, guards.now)
}

function applyOffer(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.offer' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice') {
    return { ok: false, reason: 'offer is not allowed' }
  }
  const allowed = current.status == null
    || current.status === 'requested'
    || current.status === 'offered'
    || current.status === 'reschedule_requested'
    || current.status === 'confirmed'
  if (!allowed) {
    return { ok: false, reason: 'offer is not allowed' }
  }
  const slots = command.slots
    .map((slot) => slotFromRange(slot.id, slot.from, slot.to))
    .filter((slot): slot is AppointmentSlotRecord => slot != null)
  if (slots.length === 0) {
    return { ok: false, reason: 'offer needs a slot' }
  }
  const keepConfirmed = command.replaces === true ? null : current.appointmentSlotId
  const expiresAt = command.exp != null
    ? command.exp * (command.exp < 1_000_000_000_000 ? 1000 : 1)
    : guards.now + appointmentOfferDeadlineMs
  return accept(current, command, 'offered', slots, keepConfirmed, guards.now, expiresAt)
}

function applyAccept(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.accept' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'patient' || current.status !== 'offered') {
    return { ok: false, reason: 'accept is not allowed' }
  }
  const slot = current.slots.find((item) => item.id === command.slot)
  if (slot == null) {
    return { ok: false, reason: 'slot is not in the offer' }
  }
  if (current.offerExpiresAt != null && guards.now >= current.offerExpiresAt) {
    return { ok: false, reason: 'offer has expired' }
  }
  if (!guards.slotFree(slot.start, slot.duration, current.id)) {
    return { ok: false, reason: 'slot is not free' }
  }
  return accept(current, command, 'confirmed', current.slots, slot.id, guards.now)
}

function applyReject(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.reject' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'patient' || current.status !== 'offered') {
    return { ok: false, reason: 'reject is not allowed' }
  }
  if (hasConfirmedSlot(current)) {
    return accept(current, command, 'confirmed', current.slots, current.appointmentSlotId, guards.now)
  }
  const windows = command.windows != null ? slotsFromWindows(command.windows) : current.slots
  return accept(current, command, 'requested', windows, null, guards.now)
}

function applyConfirm(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.confirm' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice') {
    return { ok: false, reason: 'confirm is not allowed' }
  }
  const allowed = current.status == null
    || current.status === 'requested'
    || current.status === 'offered'
    || current.status === 'reschedule_requested'
    || current.status === 'confirmed'
  if (!allowed) {
    return { ok: false, reason: 'confirm is not allowed' }
  }
  const slot = slotFromRange(command.slot.id, command.slot.from, command.slot.to)
  if (slot == null || !guards.slotFree(slot.start, slot.duration, current.id)) {
    return { ok: false, reason: 'slot is not available' }
  }
  return accept(current, command, 'confirmed', [slot], slot.id, guards.now)
}

function applyDecline(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.decline' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice') {
    return { ok: false, reason: 'decline is not allowed' }
  }
  if (current.status === 'requested') {
    return accept(current, command, 'declined', current.slots, current.appointmentSlotId, guards.now)
  }
  if (current.status === 'reschedule_requested') {
    return accept(current, command, 'confirmed', current.slots, current.appointmentSlotId, guards.now)
  }
  return { ok: false, reason: 'decline is not allowed' }
}

function applyReschedule(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.reschedule' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'patient' || current.status !== 'confirmed') {
    return { ok: false, reason: 'reschedule is not allowed' }
  }
  const windows = command.windows != null ? slotsFromWindows(command.windows) : current.slots
  return accept(current, command, 'reschedule_requested', windows, current.appointmentSlotId, guards.now)
}

function applyCancel(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.cancel' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'patient' && actor !== 'practice') {
    return { ok: false, reason: 'cancel is not allowed' }
  }
  const allowed = current.status === 'requested'
    || current.status === 'offered'
    || current.status === 'confirmed'
    || current.status === 'reschedule_requested'
  if (!allowed) {
    return { ok: false, reason: 'cancel is not allowed' }
  }
  return accept(current, command, 'cancelled', current.slots, current.appointmentSlotId, guards.now)
}

function applyRemind(
  current: AppointmentCase,
  command: Extract<AppointmentCommand, { t: 'appt.remind' }>,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice' || current.status !== 'confirmed') {
    return { ok: false, reason: 'remind is not allowed' }
  }
  return accept(current, command, 'confirmed', current.slots, current.appointmentSlotId, guards.now)
}

function applyElapse(
  current: AppointmentCase,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'timer') {
    return { ok: false, reason: 'elapse is not allowed' }
  }
  const slot = confirmedSlot(current)
  const allowed = current.status === 'confirmed'
    || current.status === 'reschedule_requested'
    || (current.status === 'offered' && hasConfirmedSlot(current))
  if (!allowed || slot == null || guards.now < slotEnd(slot)) {
    return { ok: false, reason: 'slot has not ended' }
  }
  const next = accept(current, { t: 'appt.elapse' }, 'elapsed', current.slots, current.appointmentSlotId, guards.now)
  if (!next.ok) {
    return next
  }
  return { ok: true, command: next.command, next: { ...next.next, elapsedAt: guards.now } }
}

function applyComplete(
  current: AppointmentCase,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice') {
    return { ok: false, reason: 'complete is not allowed' }
  }
  if (current.status === 'elapsed') {
    return accept(current, { t: 'appt.complete' }, 'completed', current.slots, current.appointmentSlotId, guards.now)
  }
  const slot = confirmedSlot(current)
  if (current.status !== 'confirmed' || slot == null || guards.now < slot.start) {
    return { ok: false, reason: 'slot has not started' }
  }
  return accept(current, { t: 'appt.complete' }, 'completed', current.slots, current.appointmentSlotId, guards.now)
}

function applyNoShow(
  current: AppointmentCase,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'practice') {
    return { ok: false, reason: 'no show is not allowed' }
  }
  if (current.status === 'elapsed') {
    return accept(current, { t: 'appt.no_show' }, 'no_show', current.slots, current.appointmentSlotId, guards.now)
  }
  const slot = confirmedSlot(current)
  if (current.status !== 'confirmed' || slot == null || guards.now < slot.start) {
    return { ok: false, reason: 'slot has not started' }
  }
  return accept(current, { t: 'appt.no_show' }, 'no_show', current.slots, current.appointmentSlotId, guards.now)
}

function applyClose(
  current: AppointmentCase,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'timer' || current.status !== 'elapsed') {
    return { ok: false, reason: 'close is not allowed' }
  }
  const elapsedAt = current.elapsedAt ?? current.lastEventAt
  if (guards.now < elapsedAt + appointmentCloseDeadlineMs) {
    return { ok: false, reason: 'deadline has not passed' }
  }
  return accept(current, { t: 'appt.close' }, 'closed', current.slots, current.appointmentSlotId, guards.now)
}

function applyExpire(
  current: AppointmentCase,
  actor: AppointmentActor,
  guards: AppointmentGuardContext
): AppointmentApplyResult {
  if (actor !== 'timer') {
    return { ok: false, reason: 'expire is not allowed' }
  }
  if (current.status === 'offered' && hasConfirmedSlot(current)) {
    const expiresAt = current.offerExpiresAt ?? current.lastEventAt + appointmentOfferDeadlineMs
    if (guards.now < expiresAt) {
      return { ok: false, reason: 'deadline has not passed' }
    }
    return accept(current, { t: 'appt.expire' }, 'confirmed', current.slots, current.appointmentSlotId, guards.now)
  }
  if (current.status === 'requested' || current.status === 'reschedule_requested') {
    if (guards.now < current.lastEventAt + appointmentResponseDeadlineMs) {
      return { ok: false, reason: 'deadline has not passed' }
    }
    return accept(current, { t: 'appt.expire' }, 'expired', current.slots, current.appointmentSlotId, guards.now)
  }
  if (current.status === 'offered' && !hasConfirmedSlot(current)) {
    const expiresAt = current.offerExpiresAt ?? current.lastEventAt + appointmentOfferDeadlineMs
    if (guards.now < expiresAt) {
      return { ok: false, reason: 'deadline has not passed' }
    }
    return accept(current, { t: 'appt.expire' }, 'expired', current.slots, current.appointmentSlotId, guards.now)
  }
  return { ok: false, reason: 'expire is not allowed' }
}

function slotsFromWindows(windows: AppointmentWindow[]): AppointmentSlotRecord[] {
  return windows
    .map((window, index) => slotFromRange(`window-${index + 1}`, window.from, window.to))
    .filter((slot): slot is AppointmentSlotRecord => slot != null)
}

function accept(
  current: AppointmentCase,
  command: AppointmentCommand,
  status: AppointmentRequestStatus,
  slots: AppointmentSlotRecord[],
  appointmentSlotId: string | null,
  now: number,
  offerExpiresAt: number | null = null
): AppointmentApplyResult {
  return {
    ok: true,
    command,
    next: {
      ...current,
      status,
      slots,
      appointmentSlotId,
      offerExpiresAt: status === 'offered' ? offerExpiresAt : null,
      lastEventAt: now || current.lastEventAt,
      requestSequenceNumber: current.requestSequenceNumber + 1,
    },
  }
}
