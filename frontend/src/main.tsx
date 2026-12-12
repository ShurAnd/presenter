import { StrictMode, Suspense, lazy, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import AgentApp from './AgentApp';
import {
  exitAfterRoleSwitchFailure,
  ROLE_SWITCH_RESET_EVENT,
  ROLE_SWITCH_START_EVENT,
  roleSwitchState,
  type FrontendRole,
  type RoleSwitchStatus,
} from './roleSwitch';
import './styles.css';

const ControllerApp = lazy(() => import('./App'));

function SwitchOverlay({ status }: { status: RoleSwitchStatus | null }) {
  const phase = status?.phase ?? 'stopping';
  const failed = phase === 'failed' || phase === 'unconfirmed';
  const title = phase === 'starting'
    ? 'Запуск нового режима'
    : failed
      ? 'Переключение не завершено'
      : 'Завершение текущего режима';
  return (
    <div className="role-switch-overlay" role="status" aria-live="assertive">
      <section className="role-switch-card">
        <strong>{title}</strong>
        {!failed && <span>{phase === 'starting' ? 'Подтверждение готовности интерфейса…' : 'Освобождение ресурсов…'}</span>}
        {status?.error && <p className="bad">{status.error}</p>}
        {status?.unconfirmed.map((reason) => <small className="bad" key={reason}>{reason}</small>)}
        {failed
          ? <button className="danger" onClick={() => void exitAfterRoleSwitchFailure()}>Завершить программу</button>
          : <small>Не закрывайте программу до подтверждения запуска нового режима.</small>}
      </section>
    </div>
  );
}

function Root() {
  const [role, setRole] = useState<FrontendRole | null>(null);
  const [status, setStatus] = useState<RoleSwitchStatus | null>(null);
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    let alive = true;
    void invoke<FrontendRole>('frontend_role')
      .then((value) => {
        if (!alive) return;
        setRole(value);
        setSwitching(value.lifecycle !== 'running');
      })
      .catch((reason) => {
        if (alive) setError(`Не удалось получить роль приложения: ${String(reason)}`);
      });
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    let alive = true;
    let timer = 0;
    const start = () => {
      setSwitching(true);
      setStatus(null);
    };
    const reset = () => {
      setSwitching(false);
      setStatus(null);
    };
    window.addEventListener(ROLE_SWITCH_START_EVENT, start);
    window.addEventListener(ROLE_SWITCH_RESET_EVENT, reset);
    const poll = async () => {
      if (!alive) return;
      try {
        const next = await roleSwitchState();
        if (alive) setStatus(next);
        if (alive && next.phase === 'running' && role?.lifecycle === 'starting') {
          setRole({ ...role, lifecycle: 'running' });
          setSwitching(false);
        }
      } catch {
        // The original view reports IPC errors while the Rust transition continues.
      }
      if (alive) timer = window.setTimeout(poll, 250);
    };
    void poll();
    return () => {
      alive = false;
      window.clearTimeout(timer);
      window.removeEventListener(ROLE_SWITCH_START_EVENT, start);
      window.removeEventListener(ROLE_SWITCH_RESET_EVENT, reset);
    };
  }, [role]);

  if (error) return <main className="boot bad">{error}</main>;
  if (!role) return <main className="boot">Определение роли Presentator…</main>;
  const canMountRole = ['running', 'starting'].includes(role.lifecycle);
  const showTransition = switching || !canMountRole;
  return (
    <>
      {canMountRole && (role.role === 'agent' ? <AgentApp /> : (
        <Suspense fallback={<main className="boot">Загрузка рабочего места оператора…</main>}>
          <ControllerApp />
        </Suspense>
      ))}
      {showTransition && <SwitchOverlay status={status} />}
    </>
  );
}

void invoke<number>('frontend_boot')
  .then((version) => console.info(`presentator frontend api=${version}`))
  .catch((error) => console.error(`frontend_boot failed: ${String(error)}`));

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
