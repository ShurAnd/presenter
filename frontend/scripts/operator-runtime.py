"""Production JS + Rust API through an isolated Playwright stdio bridge, no hardware."""
from playwright.sync_api import sync_playwright
from pathlib import Path
import json, subprocess, os

exe = Path('../target/debug/examples/operator_stdio'+('.exe' if os.name=='nt' else ''))
proc = subprocess.Popen([exe],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf8')
seen=[]
def ipc(cmd,args):
    if cmd in ('frontend_boot','api_version'):return 1
    if cmd=='frontend_ready':return None
    if cmd=='pick_material_files':return ['base.wav','cue.wav']
    assert cmd in ['snapshot_and_subscribe','unsubscribe_events','poll_events','lifecycle_status','submit_command','command_result','snapshot']
    proc.stdin.write(json.dumps([cmd,args])+'\n')
    proc.stdin.flush()
    for line in proc.stdout:
        if line.startswith('RESULT '):
            value=json.loads(line[7:])
            if cmd=='snapshot_and_subscribe':print('Rust Snapshot',value['snapshot']['lifecycle'])
            if cmd=='submit_command':seen.append(args['request']['command']['type'])
            if cmd=='command_result':
                print(seen[-1],value['status'])
                assert not value.get('error'),value['status']
            return value
    raise RuntimeError('Rust adapter stopped')
try:
    with sync_playwright() as pw:
        browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM','/usr/bin/chromium'))
        p=browser.new_page()
        p.set_default_timeout(5000)
        p.expose_function('rustInvoke',ipc)
        p.add_init_script('window.__TAURI_INTERNALS__={invoke:(cmd,args)=>window.rustInvoke(cmd,args||{})}')
        p.on('pageerror',lambda e: print('UI error',e))
        p.goto('http://127.0.0.1:1421')
        def click(text):p.get_by_role('button',name=text,exact=True).first.click()
        click('Плеер')
        click('Добавить аудио')
        p.locator('button.track').first.dblclick()
        p.locator('.transport').get_by_text('Играет',exact=True).wait_for()
        p.locator('button.track').nth(1).click()
        click('♫ Воспроизвести вставкой')
        p.locator('.transport strong').get_by_text('Вставка',exact=False).or_(p.locator('.transport strong').filter(has_text='Вставка')).first.wait_for()
        click('ВКС')
        p.get_by_placeholder('Название').fill('Test')
        p.get_by_placeholder('Адрес',exact=True).fill('room@example.org')
        click('+ Добавить')
        p.locator('.favorite').first.wait_for()
        click('Презентации');click('Таймер')
        p.locator('dialog input[type=number]').fill('90')
        click('Применить');p.wait_for_timeout(300);p.keyboard.press('Escape')
        click('Плеер');click('Завершить вставку')
        p.locator('.transport strong').filter(has_text='base.wav').wait_for()
        p.wait_for_timeout(350)
        snap=ipc('snapshot',{})
        assert snap['audio']['current_id'] and not snap['audio'].get('insert_id')
        assert snap['scene']['local_timer']['total_seconds']==90
        assert snap['vinteo']['favorites'][0]['name']=='Test'
        print('PASS',seen)
        browser.close()
finally:
    proc.stdin.close()
    assert proc.wait(timeout=10)==0
