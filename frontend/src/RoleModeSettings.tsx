import { useState } from 'react';
import type { AppRole } from './roleSwitch';

export function RoleModeSettings({
  currentRole,
  onRequest,
}: {
  currentRole: AppRole;
  onRequest: () => Promise<boolean>;
}) {
  const [requested, setRequested] = useState(false);
  const target: AppRole = currentRole === 'controller' ? 'agent' : 'controller';
  return (
    <section className="role-mode-settings" aria-label="Режим работы программы">
      <b>Режим работы программы</b>
      <div className="role-mode-options">
        <span className={currentRole === 'controller' ? 'selected' : ''}>
          <strong>Оператор</strong>
          <small>Управление материалами и экранами.</small>
        </span>
        <span className={currentRole === 'agent' ? 'selected' : ''}>
          <strong>Агент</strong>
          <small>Воспроизведение материалов на экране.</small>
        </span>
      </div>
      <button
        className="primary"
        disabled={requested}
        onClick={() => {
          setRequested(true);
          void onRequest().then((started) => {
            if (!started) setRequested(false);
          });
        }}
      >
        {target === 'controller' ? 'Перейти в режим Оператор' : 'Перейти в режим Агент'}
      </button>
    </section>
  );
}
