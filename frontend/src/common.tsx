import { createContext, useContext, useState, useRef, useEffect, type ReactNode, type RefObject } from 'react';
import { ApplicationClient } from './api';
import type { Snapshot, Readiness, CommandReceipt } from './types';
import type { Commands } from './commands';

export const client = new ApplicationClient();
export type DialogName =
  | 'Настройки'
  | 'Диагностика'
  | 'Таймер'
  | 'Мероприятие'
  | 'Синхронизация'
  | 'Vinteo'
  | 'Пароль'
  | 'Материал'
  | 'Подтверждение';
export type Send = <K extends keyof Commands>(
  type: K,
  ...args: Commands[K] extends void ? [] : [Commands[K]]
) => Promise<boolean>;
interface UI {
  s: Snapshot;
  send: Send;
  open: (name: DialogName | null) => void;
  confirm: (text: string, action: () => void) => void;
  run: (action: () => Promise<CommandReceipt>, secret?: boolean) => Promise<boolean>;
  report: (message: string) => void;
  dark: boolean;
  toggle: () => void;
  receipt?: CommandReceipt;
  dropTarget: RefObject<HTMLElement | null>;
}
export const Context = createContext<UI | null>(null);
export function useUI() {
  return useContext(Context)!;
}
export function usePref(key: string, initial: number) {
  const name = 'operator.' + key;
  const [value, set] = useState(() => {
    try {
      const n = Number(localStorage.getItem(name) ?? initial);
      return Number.isFinite(n) ? n : initial;
    } catch {
      return initial;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(name, String(value));
    } catch {
      /* Session only */
    }
  }, [name, value]);
  return [value, set] as const;
}
const labels: Record<string, string> = {
  loading: 'Загрузка',
  saving: 'Сохранение',
  done: 'Завершено',
  planned: 'Запланировано',
  waiting_for_raster: 'Ожидание Raster',
  ready_to_export: 'Можно экспортировать',
  disconnected: 'Отключено',
  showing: 'Идёт показ',
  shown: 'Показ подтверждён',
  sync_required: 'Нужна синхронизация',
  not_participating: 'Не участвует',
  never_started: 'Не запускалась',
  stop_pending: 'Ожидание остановки',
  confirmed_stopped: 'Остановлено',
  starting: 'Запуск',
  shutting_down: 'Завершение',
  startup_failed: 'Ошибка запуска',
  result_unavailable: 'Результат недоступен',
  unknown_command: 'Неизвестная команда',
  accepted: 'Принято в обработку',
  dispatched: 'Отправлено',
  running: 'В работе',
  completed: 'Выполнено',
  failed: 'Ошибка',
  partial: 'Частично',
  pending: 'Ожидание',
  unconfirmed: 'Нет подтверждения',
  ready: 'Готово',
  transferring: 'Передача',
  missing: 'Не передано',
  queued: 'В очереди',
  preparing: 'Подготовка',
  error: 'Ошибка',
  cancelled: 'Отменено',
  connected: 'Соединение установлено',
  connecting: 'Подключение',
  unknown: 'Неизвестно',
  authenticated: 'Вход выполнен',
  not_required: 'Не требуется',
  authenticating: 'Авторизация',
  expired: 'Сессия истекла',
  offline: 'Нет связи',
  online: 'На связи',
  disabled: 'Отключено',
  idle: 'Нет активности',
  paused: 'Пауза',
  playing: 'Играет',
  stopped: 'Остановлено',
  stopping: 'Остановка',
  active: 'Активно',
  opening: 'Открытие',
  closing: 'Закрытие',
  dialing: 'Набор номера',
  ringing: 'Вызов',
  incoming: 'Входящий',
  disconnecting: 'Отключение',
  no_active_show: 'Нет активного показа',
  no_ready_material: 'Нет готового материала',
  no_targets: 'Нет участников. Проверьте локальный экран',
  navigation_boundary: 'Граница показа',
  busy: 'Занято',
  unsupported: 'Недоступно в этом режиме',
  not_connected: 'Нет подключения',
  fleet_not_running: 'Проверьте Fleet и синхронизацию',
  recovery_pending: 'Требуется решение о восстановлении',
  background: 'Фон',
  clock: 'Часы',
  timer: 'Таймер',
  powerpoint: 'PPT',
  pdf: 'PDF',
  video: 'Видео',
  image: 'Фото',
  rejected: 'Отклонено',
  operation_pending: 'Ожидание операции',
  runtime_stopped: 'Runtime остановлен',
};
export function tr(key?: string) {
  return key ? (labels[key] ?? key) : '—';
}
export function time(n: number) {
  return Math.floor(n / 60) + ':' + String(Math.floor(n % 60)).padStart(2, '0');
}
export function Button({
  ready,
  action,
  children,
  title,
  style = '',
}: {
  ready?: Readiness | boolean;
  action: () => void;
  children: ReactNode;
  title?: string;
  style?: string;
}) {
  const off = typeof ready === 'object' ? !ready.available : ready === false;
  return (
    <button
      type="button"
      className={style}
      disabled={off}
      title={
        off
          ? typeof ready === 'object' && ready.reason
            ? tr(ready.reason)
            : title || 'Недоступно в текущем состоянии'
          : title
      }
      onClick={action}
    >
      {children}
    </button>
  );
}
export function Slider({
  value,
  max,
  apply,
  enabled,
  label,
  volume = false,
}: {
  value: number;
  max: number;
  apply: (n: number) => void;
  enabled: boolean;
  label: string;
  volume?: boolean;
}) {
  const [draft, set] = useState<number>();
  const pending = useRef<number | undefined>(undefined);
  function commit() {
    const n = pending.current;
    pending.current = undefined;
    set(undefined);
    if (enabled && n !== undefined && n !== value) apply(n);
  }
  const format = volume ? (n: number) => n + '%' : time;
  return (
    <div className="row slider">
      <span>{format(draft ?? value)}</span>
      <input
        aria-label={label}
        title={enabled ? label : 'Регулировка недоступна'}
        disabled={!enabled || max <= 0}
        type="range"
        min="0"
        max={max || 1}
        step={volume ? 1 : 0.1}
        value={draft ?? value}
        onChange={(e) => {
          pending.current = e.target.valueAsNumber;
          set(pending.current);
        }}
        onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
        onPointerCancel={() => {
          pending.current = undefined;
          set(undefined);
        }}
      />
      {!volume && <span>{time(max)}</span>}
    </div>
  );
}
const paths = {
  screen: 'M3 4H21V17H3Z M12 17V21 M8 21H16',
  music: 'M9 18V6L20 3V15 M9 18a3 3 0 1 1-3-3H9 M20 15a3 3 0 1 1-3-3H20',
  camera: 'M3 6H15V18H3Z M15 10L21 6V18L15 14',
  settings:
    'M4 6H9M13 6H20M4 17H14M18 17H20 M13 6a2 2 0 1 1-4 0a2 2 0 1 1 4 0 M18 17a2 2 0 1 1-4 0a2 2 0 1 1 4 0',
  sync: 'M4 11A8 8 0 0 1 18 7L20 9M20 4V9H15 M20 13A8 8 0 0 1 6 17L4 15M4 20V15H9',
  plus: 'M4 12H20 M12 4V20',
  clock: 'M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0 M12 7V12L16 14',
};
export function Icon({ name }: { name: keyof typeof paths }) {
  return (
    <svg
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d={paths[name]} />
    </svg>
  );
}
