// Playwright init script only. Loaded before the actual React application.
(() => {
  const s = makeSnapshot(1),
    yes = { available: true };
  const log = (window.audit = {
    commands: [],
    subs: 0,
    urls: 0,
    peak: 0,
    inflight: 0,
    loads: 0,
    ready: 0,
    secret: 0,
  });
  const create = URL.createObjectURL,
    revoke = URL.revokeObjectURL;
  URL.createObjectURL = (b) => {
    log.urls++;
    return create(b);
  };
  URL.revokeObjectURL = (u) => {
    log.urls--;
    revoke(u);
  };
  s.event.name = 'Форум 2026';
  s.materials.items = [
    'Открытие форума.pptx',
    'Программа дня.pdf',
    'Заставка.mp4',
    'Схема зала.png',
    'Развитие городов.pptx',
    'Панельная дискуссия.pptx',
    'Закрытие.mp4',
  ].map((name, i) => ({
    id: String(9007199254740993n + BigInt(i)),
    name,
    kind: ['powerpoint', 'pdf', 'video', 'image', 'powerpoint', 'powerpoint', 'video'][i],
    status: i === 5 ? 'preparing' : 'ready',
    pages: [300, 14, 1, 1, 35, 0, 1][i],
    sha256: String(i).repeat(64),
    agents: {},
    transfer: { status: i === 4 ? 'transferring' : 'ready', progress: 47 },
    raster_ready: true,
    raster_slides: 15,
  }));
  Object.assign(s.fleet, { server_running: true, server_address: 'localhost' });
  Object.assign(s.sync, { active: true, lifecycle: 'running', active_transfers: 1 });
  s.participation.agents = ['Главный экран', 'Левый экран', 'Правый экран', 'Фойе'].map(
    (name, i) => ({
      agent_id: String(i),
      name,
      connected: i !== 3,
      ready: i !== 3,
      show_enabled: i !== 3,
      actual_state_known: i !== 3,
      showing: i !== 3,
      actual_display_mode: i === 3 ? undefined : i === 1 ? 'raster' : 'native',
      current_slide: i === 3 ? undefined : 7,
      restore_available: true,
    }),
  );
  Object.assign(s.audio, {
    tracks: [
      'Встреча гостей',
      'Открытие',
      'Фанфары',
      'Выход спикера',
      'Музыкальная пауза',
      'Финал',
    ].map((name, i) => ({ id: String(i + 1), name: name + '.mp3' })),
    current_id: '2',
    state: 'playing',
    duration_seconds: 284,
    position_seconds: 76,
    volume: 74,
    list: true,
    can_seek: yes,
  });
  Object.assign(s.vinteo, {
    enabled: true,
    connected: true,
    availability: 'online',
    base_url: 'https://codec.example.org',
    auth: 'authenticated',
    confirmed: true,
    call_protocol: 'SIP',
    call_state: 'connected',
    call_peer: 'Зал заседаний',
    participants: 2,
    can_check: yes,
    can_hang_up: yes,
    favorites: ['Зал заседаний', 'Студия 2', 'Пресс-центр'].map((name, i) => ({
      name,
      address: 'room' + i + '@example.org',
    })),
  });
  Object.keys(s.readiness).forEach((k) => (s.readiness[k] = yes));
  s.navigation = { next: yes, previous: yes, go_to: yes };
  const first = s.materials.items[0];
  let changed = false;
  window.scenario = (i, live = true) => {
    const m = s.materials.items[i],
      page = i === 0 ? 7 : 1;
    s.active_show = live
      ? {
          group_id: String(i + 1),
          material_id: m.id,
          material_name: m.name,
          material_sha256: m.sha256,
          target: { slide: page },
          total_slides: m.pages,
          participants: {},
          pending_confirmations: 0,
          dispatch_failures: 0,
        }
      : undefined;
    Object.assign(s.preview, {
      target_material_id: m.id,
      selected_material_id: m.id,
      page,
      name: m.name,
      material_sha256: m.sha256,
      resource: {
        page,
        material_sha256: m.sha256,
        runtime_instance_id: '1',
        preview_generation: '1',
        resource_id: m.id,
      },
    });
    Object.assign(s.playback, {
      phase: live ? 'active' : 'idle',
      engine: i === 2 ? 'video' : i === 1 ? 'pdf' : i === 3 ? 'image' : 'native',
      engine_generation: live ? String(i + 1) : '0',
      group_id: String(i + 1),
      material_id: m.id,
      material_sha256: m.sha256,
      observed: { slide: page },
      video:
        i === 2
          ? {
              position_seconds: 35,
              duration_seconds: 150,
              playing: true,
              seek_available: true,
              muted: false,
            }
          : undefined,
    });
    s.participation.agents.forEach(
      (a) => (a.current_slide = a.connected && i !== 2 ? page : undefined),
    );
    changed = true;
  };
  scenario(0);
  function bitmap(page, thumb) {
    const c = document.createElement('canvas'),
      x = c.getContext('2d'),
      pdf = s.preview.target_material_id === s.materials.items[1].id,
      video = !!s.playback.video;
    c.width = thumb ? 320 : 1280;
    c.height = thumb ? 180 : 720;
    x.scale(c.width / 1280, c.width / 1280);
    x.fillStyle = pdf ? '#ffffff' : video ? '#1a3945' : '#142c53';
    x.fillRect(0, 0, 1280, 720);
    x.fillStyle = pdf ? '#153360' : '#62dec9';
    x.font = 'bold 24px sans-serif';
    x.fillText(
      'ФОРУМ    /    2026                                        ' + String(page).padStart(2, '0'),
      80,
      100,
    );
    x.fillStyle = pdf ? '#142d52' : 'white';
    x.font = 'bold 72px sans-serif';
    x.fillText(pdf ? 'Программа дня' : video ? 'Заставка' : 'Городская среда', 80, 278);
    x.font = '34px sans-serif';
    x.fillText(
      pdf ? '10:00    Открытие форума' : video ? 'Пленарная сессия' : 'Инфраструктура и развитие',
      82,
      350,
    );
    if (pdf) {
      x.fillText('11:30    Дискуссия', 82, 426);
      x.fillText('13:00    Перерыв', 82, 502);
    } else
      for (let j = 0; j < 13; j++) {
        x.fillStyle = ['#27b7b3', '#45d5c5', '#2a638e'][j % 3];
        x.fillRect(510 + j * 62, 700 - (j + 2) * (((page + j) % 4) + 4) * 7, 48, 720);
      }
    return new Promise((resolve) =>
      c.toBlob(async (b) => resolve(await b.arrayBuffer()), 'image/jpeg'),
    );
  }
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args) => {
      switch (cmd) {
        case 'frontend_ready':
          log.ready++;
          return;
        case 'api_version':
        case 'frontend_boot':
          return 1;
        case 'lifecycle_status':
          return { lifecycle: 'running' };
        case 'snapshot_and_subscribe':
          return { subscription_id: String(++log.subs), cursor: '0', snapshot: structuredClone(s) };
        case 'unsubscribe_events':
          log.subs--;
          return true;
        case 'poll_events': {
          const events = changed ? [{ event: { type: 'state_changed' } }] : [];
          changed = false;
          return { events };
        }
        case 'snapshot':
          s.revision = String(BigInt(s.revision) + 1n);
          return structuredClone(s);
        case 'submit_secret_command':
          log.secret++;
          return { status: 'accepted' };
        case 'submit_command': {
          const c = args.request.command;
          log.commands.push(c);
          if (c.type === 'select_preview_material')
            s.preview.selected_material_id = c.params.material_id;
          if (c.type === 'audio_insert')
            Object.assign(s.audio, {
              insert_id: c.params.track_id,
              insert_state: 'playing',
              insert_position_seconds: 3,
              insert_duration_seconds: 18,
            });
          return { status: 'accepted' };
        }
        case 'preview_resource_presented':
        case 'update_video_surface':
          return;
        case 'preview_resource_bytes':
          return bitmap(args.request.resource.page, false);
        case 'thumbnail_resource_bytes':
          log.loads++;
          log.peak = Math.max(log.peak, ++log.inflight);
          await new Promise((r) => setTimeout(r, 20));
          log.inflight--;
          if (args.request.full_pdf) log.fullPage = args.request.page;
          if (args.request.material_id === s.materials.items[2].id && log.frameMisses > 0) {
            log.frameMisses--;
            throw Error('frame pending');
          }
          return bitmap(args.request.page, !args.request.full_pdf);
        default:
          throw Error(cmd);
      }
    },
  };
})();
