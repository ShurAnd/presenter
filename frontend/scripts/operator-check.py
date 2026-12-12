"""From frontend, start npm run dev first. Requires Python Playwright and Chromium."""
from playwright.sync_api import sync_playwright
from pathlib import Path
import time,os,json
out=Path(os.environ.get("OUTPUT","browser"))
out.mkdir(exist_ok=True,parents=True)
script=Path('scripts/store-selftest.ts').read_text().split('function makeSnapshot')[1].split('class FakeClient')[0]
init='function makeSnapshot'+script.replace('(revision: number): Snapshot','(revision)')+';\n'+Path('scripts/operator-browser.js').read_text()
with sync_playwright() as pw:
 b=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM','/usr/bin/chromium'),args=['--no-sandbox'])
 p=b.new_page(viewport=dict(width=1366,height=768))
 p.set_default_timeout(4000)
 errors=[]
 p.on('pageerror',lambda e: errors.append(str(e)))
 p.add_init_script(script=init)
 p.goto(os.getenv('APP_URL','http://127.0.0.1:1420'))
 ev=p.evaluate
 wait=p.wait_for_function
 def click(name):p.get_by_role('button',name=name,exact=True).first.click()
 def shot(name):
  p.wait_for_timeout(170)
  p.screenshot(path=out/(name+'.png'))
 def close():p.keyboard.press('Escape')
 def theme(name):
  click('Настройки');click(name);close()
 wait('audit.ready===1 && audit.subs===1 && audit.loads>3')
 shot('01-ppt-1366')
 p.locator('.item').nth(1).click()
 wait("document.querySelector('.item:nth-child(2)').ariaPressed==='true'")
 assert 'Открытие' in p.locator('.center strong').inner_text()
 p.keyboard.press('ArrowRight')
 wait("audit.commands.at(-1).type==='next'")
 p.locator('.item').nth(1).dblclick()
 assert ev("audit.commands.filter(x=>x.type==='start_show').length")==1
 assert ev("audit.commands.at(-1).params.material_id")=='9007199254740994'
 shot('02-selection')
 p.locator('.strip button').nth(1).click()
 assert ev("audit.commands.at(-1).type")== 'go_to_slide'
 click('+');click('Вписать')
 for key in ['ArrowRight','ArrowRight','ArrowLeft']:p.keyboard.press(key)
 assert ev("audit.commands.slice(-3).map(c=>c.type)")==['next','next','previous']
 theme('Тёмная');shot('03-dark');p.reload();wait('audit.ready===1 && audit.subs===1');assert p.locator('main.dark').count()==1;theme('Светлая')
 click('Таймер');shot('04-timer');close()
 click('Настройки');shot('05-settings');close()
 p.locator('footer button').last.click();shot('06-diagnostics');close()
 p.locator('.toolbar button').nth(2).click();shot('07-sync');close()
 before=ev('audit.commands.length')
 click('Плеер');p.keyboard.press('ArrowLeft');shot('08-audio')
 click('ВКС');p.locator('[placeholder="Номер, IP или SIP-адрес"]').fill('1234');p.keyboard.press('ArrowLeft');shot('09-vks')
 assert ev('audit.commands.length')==before
 theme('Тёмная');shot('10-vks-dark')
 click('Завершить');assert ev("audit.commands.at(-1).type")== 'vinteo_hang_up'
 click('Кодек');p.locator('[type=password]').fill('synthetic-only');click('Применить')
 wait('audit.secret===1')
 assert ev("!JSON.stringify([sessionStorage,localStorage,audit]).includes('synthetic-only')")
 click('Плеер');p.locator('button.track').nth(2).click();click('♫ Воспроизвести вставкой');shot('11-insert-dark')
 click('Завершить вставку');assert ev("audit.commands.at(-1).type")== 'audio_end_insert'
 click('Презентации');theme('Светлая')
 p.locator('.devices summary').first.click();shot('12-agents');p.locator('.devices summary').first.click()
 p.locator('.devices input[type=checkbox]').first.click()
 assert ev("audit.commands.at(-1).type")=='set_agent_show_enabled'
 for i in [1,2]:
  ev('scenario('+str(i)+')');p.wait_for_timeout(350);shot(['','13-pdf','14-video'][i])
 slider=p.locator('.center input[type=range]').bounding_box()
 x,y=slider['x'],slider['y']+12
 p.mouse.move(x+8,y);p.mouse.down();p.mouse.move(x+slider['width']*.75,y,steps=15);p.mouse.up()
 assert ev("audit.commands.filter(x=>x.params?.control?.seek).length")==1
 p.locator('.canvas').click();p.keyboard.press('Space');assert ev("audit.commands.at(-1).params.control")=='pause'
 ev('scenario(3)');p.wait_for_timeout(350);shot('17-image')
 assert ev('audit.urls===1')
 ev('scenario(0,false)');p.wait_for_timeout(350)
 n=ev('audit.commands.length')
 p.locator('.strip button').nth(2).click()
 assert ev('audit.commands.length')==n
 ev('scenario(0)');p.wait_for_timeout(400)
 session=p.context.new_cdp_session(p);session.send('Performance.enable')
 def metrics():return {m['name']:m['value'] for m in session.send('Performance.getMetrics')['metrics']}
 m=metrics();start=time.monotonic()
 for i in range(0,300,10):
  ev('document.querySelector(".strip").scrollLeft='+str(i*112));p.wait_for_timeout(48)
 p.wait_for_timeout(400)
 end=metrics()
 print('300 slides, elapsed s',round(time.monotonic()-start,3),'renderer task s',round(end['TaskDuration']-m['TaskDuration'],3),'JS heap bytes',end['JSHeapUsedSize'])
 print('resources',ev('({...audit,commands:undefined})'))
 assert ev('audit.urls<20 && audit.peak<=3 && audit.subs===1')
 for w,h in [(1280,720),(1366,768),(1600,900),(1920,1080),(2560,1440),(960,600)]:
  p.set_viewport_size(dict(width=w,height=h));p.wait_for_timeout(180)
  print(w,h,ev("document.querySelector('.canvas').getBoundingClientRect().toJSON()"))
  assert ev('document.body.scrollWidth===innerWidth && document.querySelector("main").scrollWidth<=innerWidth')
  shot('15-size-'+str(w))
 session.send("Emulation.setDeviceMetricsOverride",dict(width=1280,height=720,deviceScaleFactor=1.5,mobile=False))
 shot('16-dpr150')
 for ratio in [1.25,2]:
  session.send("Emulation.setDeviceMetricsOverride",dict(width=1280,height=720,deviceScaleFactor=ratio,mobile=False))
  shot('18-dpr-'+str(ratio))
 ev('scenario(1,false)')
 wait("document.querySelector('.center strong').innerText.includes('Программа')")
 count=ev('audit.commands.length')
 p.keyboard.press('ArrowRight')
 wait("audit.fullPage===2 && document.querySelector('.canvas img')?.naturalWidth===1280")
 assert ev("audit.commands.length")==count
 p.locator('.strip button').nth(2).click()
 wait("audit.fullPage===3 && document.querySelector('.canvas img')?.naturalWidth===1280")
 assert ev("audit.commands.length")==count
 ev('audit.frameMisses=2;scenario(2,false)')
 wait("audit.frameMisses===0 && document.querySelector('.canvas img')?.naturalWidth===320", timeout=7000)
 assert 'Ошибка превью' not in p.locator('.center').inner_text()
 print('PASS PDF pages 2/3 full size, no live command; delayed video thumbnail')
 assert not errors,errors
 print('PASS',ev('audit.commands.map(c=>c.type)'))
 b.close()
