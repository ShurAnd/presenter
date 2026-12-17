import { useEffect, useRef, useState } from 'react';
import { client, Icon, useUI } from './common';
import type {
  FleetSetupCommand,
  FleetSetupSnapshot,
  FleetTrustedDevice,
} from './fleetSetupTypes';

function errorText(reason: unknown): string {
  if (reason && typeof reason === 'object' && 'message' in reason) {
    return String((reason as { message: unknown }).message);
  }
  return String(reason);
}

function expiry(seconds?: number): string {
  return seconds ? new Date(seconds * 1000).toLocaleString('ru-RU') : 'бессрочно';
}

function TrustedRow({
  device,
  busy,
  execute,
}: {
  device: FleetTrustedDevice;
  busy: boolean;
  execute: (command: FleetSetupCommand, success?: string) => Promise<boolean>;
}) {
  const { confirm } = useUI();
  const [name, setName] = useState(device.name);
  const blocked = device.blocked || device.operator_disconnected;
  return (
    <div className="row wrap fleet-trust-row">
      <span className={device.online ? 'ok' : 'muted'}>{device.online ? '●' : '○'}</span>
      <input aria-label={`Имя ${device.agent_id}`} value={name} disabled={busy} onChange={(event) => setName(event.target.value)} />
      <button disabled={busy || !name.trim()} onClick={() => void execute({ type: 'rename_device', params: { agent_id: device.agent_id, name: name.trim() } }, 'Имя сохранено')}>
        Переименовать
      </button>
      <button disabled={busy} onClick={() => void execute({ type: 'set_device_blocked', params: { agent_id: device.agent_id, blocked: !blocked } })}>
        {blocked ? 'Разблокировать' : 'Заблокировать'}
      </button>
      <button
        className="danger"
        disabled={busy}
        onClick={() => confirm(`Отозвать доверие ${device.name}? Для повторного подключения потребуется новая регистрация.`, () => {
          void execute({ type: 'remove_device', params: { agent_id: device.agent_id, confirmed: true } });
        })}
      >
        Отозвать
      </button>
    </div>
  );
}

export function FleetSetup() {
  const { send, confirm } = useUI();
  const [setup, setSetup] = useState<FleetSetupSnapshot | null>(null);
  const [listen, setListen] = useState('');
  const [port, setPort] = useState(15900);
  const [advertised, setAdvertised] = useState('');
  const [controllerName, setControllerName] = useState('Presentator Controller');
  const [invitationName, setInvitationName] = useState('Регистрация устройств');
  const [expiryHours, setExpiryHours] = useState('24');
  const [maxRegistrations, setMaxRegistrations] = useState(100);
  const [loopbackAck, setLoopbackAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const draftsReady = useRef(false);

  const apply = (snapshot: FleetSetupSnapshot) => {
    setSetup(snapshot);
    if (!draftsReady.current) {
      draftsReady.current = true;
      setListen(snapshot.listen);
      setPort(snapshot.port);
      setAdvertised(snapshot.advertised_address || snapshot.local_ipv4[0] || '127.0.0.1');
      setControllerName(snapshot.controller_name);
      setInvitationName(snapshot.invitation_name);
      setExpiryHours(String(snapshot.expiry_hours ?? 0));
      setMaxRegistrations(snapshot.max_registrations);
    }
  };

  const refresh = async () => {
    try {
      apply(await client.fleetSetupSnapshot());
      setError('');
    } catch (reason) {
      setError(errorText(reason));
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  const execute = async (command: FleetSetupCommand, success?: string): Promise<boolean> => {
    if (busy) return false;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const outcome = await client.fleetSetupExecute(command);
      apply(outcome.snapshot);
      setNotice(success ?? outcome.message);
      return true;
    } catch (reason) {
      setError(errorText(reason));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const saveServer = () => execute({
    type: 'save_server',
    params: { listen: listen.trim(), port, advertised_address: advertised.trim() },
  }, 'Настройки сервера сохранены');

  const start = async () => {
    if (!(await saveServer())) return;
    setBusy(true);
    try {
      const accepted = await send('start_fleet', { input: { sync: { max_parallel: 2, rate_mbit: 0 } } });
      if (accepted) {
        setNotice('Команда запуска принята; проверяется состояние сервера');
        for (const delay of [150, 500, 1200]) {
          window.setTimeout(() => void refresh(), delay);
        }
      } else {
        await refresh();
      }
    } finally {
      setBusy(false);
    }
  };

  const stop = async () => {
    setBusy(true);
    try {
      if (await send('stop_fleet')) window.setTimeout(() => void refresh(), 300);
    } finally {
      setBusy(false);
    }
  };

  const exportEnrollment = async (clipboard: boolean) => {
    let destination: string | undefined;
    if (!clipboard) {
      try {
        destination = (await client.pickSavePath('Presentator.fleet')) ?? undefined;
      } catch (reason) {
        setError(errorText(reason));
        return;
      }
      if (!destination) return;
    }
    await execute({
      type: 'export_enrollment',
      params: {
        input: {
          controller_name: controllerName.trim(),
          invitation_name: invitationName.trim(),
          advertised_address: advertised.trim(),
          expiry_hours: expiryHours === '0' ? undefined : Number(expiryHours),
          max_registrations: maxRegistrations,
          loopback_ack: loopbackAck,
          destination,
          copy_to_clipboard: clipboard,
        },
      },
    }, clipboard ? 'Приглашение скопировано в формате .fleet' : undefined);
  };

  const running = setup?.server_running ?? false;
  const loopback = /^(127\.|localhost$|::1$|\[::1\]$)/.test(advertised.trim());
  const certificate = setup?.certificate;

  return (
    <div className="stack fleet-setup">
      <b>Сервер <small className={running ? 'ok' : 'muted'}>{running ? 'работает' : 'остановлен'}</small></b>
      <div className="row wrap">
        <span className={running ? 'ok' : 'muted'}>{running ? '●' : '○'}</span>
        <span className="grow cut">{running ? setup?.server_address : 'Fleet не запущен'}</span>
        <small>Подключено: {setup?.connected_agents ?? 0}</small>
        <button title="Обновить состояние" disabled={busy} onClick={() => void refresh()}><Icon name="sync" /></button>
      </div>
      <div className="fleet-form">
        <label>Bind address<input aria-label="Bind address" value={listen} disabled={running || busy} placeholder="0.0.0.0 (все интерфейсы)" onChange={(event) => setListen(event.target.value)} /></label>
        <label>Порт<input aria-label="Fleet port" type="number" min={1} max={65535} value={port} disabled={running || busy} onChange={(event) => setPort(Number(event.target.value))} /></label>
        <label className="fleet-wide">Advertised address для Agent
          <input aria-label="Advertised address" list="fleet-local-addresses" value={advertised} disabled={busy} onChange={(event) => setAdvertised(event.target.value)} />
          <datalist id="fleet-local-addresses">
            {(setup?.local_ipv4 ?? []).map((address) => <option key={address} value={address} />)}
          </datalist>
        </label>
      </div>
      <small>Bind — интерфейс сервера; advertised — адрес, который Agent внесёт в файл подключения.</small>
      {loopback && <small className="warn">Loopback подходит только для локального стенда, не для физических планшетов.</small>}
      <div className="row wrap">
        <button className="primary" disabled={busy || !advertised.trim() || port < 1} onClick={() => void (running ? stop() : start())}>
          {running ? 'Остановить' : 'Запустить'}
        </button>
        <button disabled={running || busy} onClick={() => void saveServer()}>Сохранить параметры</button>
        <span className="bad">{setup?.server_error}</span>
      </div>

      <b>Подключение устройств</b>
      <div className="fleet-form">
        <label>Имя Controller<input value={controllerName} disabled={busy} onChange={(event) => setControllerName(event.target.value)} /></label>
        <label>Название приглашения<input value={invitationName} disabled={busy} onChange={(event) => setInvitationName(event.target.value)} /></label>
        <label>Срок действия
          <select value={expiryHours} disabled={busy} onChange={(event) => setExpiryHours(event.target.value)}>
            <option value="1">1 час</option>
            <option value="24">24 часа</option>
            <option value="168">7 дней</option>
            <option value="720">30 дней</option>
            <option value="0">Бессрочно</option>
          </select>
        </label>
        <label>Лимит регистраций<input type="number" min={1} max={1000} value={maxRegistrations} disabled={busy} onChange={(event) => setMaxRegistrations(Math.max(1, Math.min(1000, Number(event.target.value))))} /></label>
      </div>
      <label className="check">
        <input type="checkbox" checked={setup?.manual_approval ?? false} disabled={busy} onChange={(event) => void execute({ type: 'set_manual_approval', params: { manual: event.target.checked } })} />
        Подтверждать новые устройства вручную
      </label>
      {expiryHours === '0' && <small className="warn">Бессрочное приглашение действует до аннулирования. Передавайте его только доверенным пользователям.</small>}
      {loopback && <label className="check warn"><input type="checkbox" checked={loopbackAck} onChange={(event) => setLoopbackAck(event.target.checked)} />Использовать loopback только для локального стенда</label>}
      <div className="row wrap">
        <button disabled={busy || !controllerName.trim() || !invitationName.trim() || !advertised.trim()} onClick={() => void exportEnrollment(false)}>Сохранить .fleet</button>
        <button disabled={busy || !controllerName.trim() || !invitationName.trim() || !advertised.trim()} onClick={() => void exportEnrollment(true)}>Копировать приглашение</button>
      </div>
      <small>Agent: импортировать файл либо «Вставить файл» в настройках и подтвердить подключение.</small>

      <details className="fleet-section">
        <summary>Приглашения <small>{setup?.invites.length ?? 0}</small></summary>
        <div className="stack">
          {setup?.invites.map((invite) => (
            <div className="row wrap" key={invite.id}>
              <b className="cut grow" title={invite.name}>{invite.name}</b>
              <small>{expiry(invite.expires_at)} · {invite.used}/{invite.max_registrations} · {invite.state}</small>
              <button disabled={busy} onClick={() => void execute({ type: 'revoke_invite', params: { invite_id: invite.id } })}>Аннулировать</button>
            </div>
          ))}
          {!setup?.invites.length && <small>Активных и истёкших приглашений нет.</small>}
          {!!setup?.invites.length && (
            <button className="danger" disabled={busy} onClick={() => confirm('Аннулировать все приглашения? Уже зарегистрированные устройства сохранят доверие.', () => {
              void execute({ type: 'revoke_all_invites', params: { confirmed: true } });
            })}>Аннулировать все</button>
          )}
        </div>
      </details>

      <details className="fleet-section">
        <summary>Доверенные устройства <small>{setup?.trusted.length ?? 0} · ожидают {setup?.pending.length ?? 0}</small></summary>
        <div className="stack">
          {setup?.pending.map((device) => (
            <div className="row wrap" key={device.request_id}>
              <b className="cut grow">{device.name}</b>
              <small>Код {device.code} · до {expiry(device.expires_at)}</small>
              <button disabled={busy} onClick={() => void execute({ type: 'approve_pending', params: { request_id: device.request_id, name: device.name } })}>Принять</button>
              <button disabled={busy} onClick={() => void execute({ type: 'reject_pending', params: { request_id: device.request_id } })}>Отклонить</button>
            </div>
          ))}
          {setup?.trusted.map((device) => <TrustedRow key={device.agent_id} device={device} busy={busy} execute={execute} />)}
          {!setup?.pending.length && !setup?.trusted.length && <small>Зарегистрированных и ожидающих устройств нет.</small>}
        </div>
      </details>

      <details className="fleet-section">
        <summary>Сертификат и безопасность</summary>
        <div className="stack">
          {certificate ? <>
            <span>{certificate.indefinite ? 'Сертификат действителен' : `Действителен до ${certificate.not_after}`}{certificate.days_left !== undefined ? ` · ${certificate.days_left} дн.` : ''}</span>
            <small className="fingerprint">SHA-256 {certificate.fingerprint}</small>
          </> : <span className="muted">Сертификат будет создан при запуске Fleet.</span>}
          {setup?.identity_error && <span className="bad">{setup.identity_error}</span>}
          <small>Замена потребует обновить файл подключения на ранее настроенных Agent. Доверенный реестр и резервные копии сохраняются.</small>
          <button className="danger" disabled={busy || running} onClick={() => confirm('Заменить сертификат Controller? Ранее настроенным Agent потребуется новый файл подключения.', () => {
            void execute({ type: 'replace_certificate', params: { confirmed: true } });
          })}>Заменить сертификат</button>
        </div>
      </details>
      {(error || notice || setup?.message) && <span className={error ? 'bad' : 'ok'}>{error || notice || setup?.message}</span>}
    </div>
  );
}
