"""Drives a debug build on the real desktop with messages sent only to DUCKDOCK's own windows.
Uses a throwaway settings folder and can run next to the real DUCKDOCK.   python tests/live.py [picture folder]"""
import ctypes as C, json, os, pathlib, shutil, subprocess, sys, tempfile, time
from ctypes import wintypes as W
u = C.WinDLL('user32'); u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.FindWindowW.restype = u.FindWindowExW.restype = W.HWND
u.FindWindowExW.argtypes = [W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR]
u.SendMessageW.argtypes = u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
u.IsWindowVisible.argtypes = [W.HWND]; u.GetWindowRect.argtypes = [W.HWND, C.c_void_p]
TARGET = pathlib.Path(json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--no-deps'], capture_output=True, text=True, cwd=pathlib.Path(__file__).parent.parent).stdout)['target_directory'])
EXE = TARGET / 'debug/duckdock.exe'
home = tempfile.mkdtemp(prefix='duckdock-live-'); env = dict(os.environ, DUCKDOCK_HOME=home, DUCKDOCK_DESKTOP=home + '\\desktop', DUCKDOCK_UPDATE_FEED=home + '\\feed.json')
# An invented desktop, so nothing here can touch real files.
desktop = pathlib.Path(home, 'desktop'); desktop.mkdir(); (desktop / 'sp').mkdir()
for n in ('Factorio.url', 'Deadlock.url', 'Bodycam.url'): (desktop / n).write_text('[InternetShortcut]\nURL=steam://rungameid/1')
for n in ('Steam.txt', 'Spotify.txt', 'Reaper.txt', 'Betaflight.txt', 'VLC.txt', 'Obsidian.txt', 'QGIS.txt', 'Recuva.zip', 'CV.pdf'): (desktop / n).write_text('x')
portal = pathlib.Path(home, 'shared'); portal.mkdir(); (portal / 'żaba.txt').write_text('x'); (portal / 'sub').mkdir()
probe = pathlib.Path(home, 'plugins/probe'); probe.mkdir(parents=True)
(probe / 'plugin.json').write_text(json.dumps({'name': 'Probe', 'description': 'For the test', 'run': [sys.executable, 'main.py']}))
(probe / 'main.py').write_text('''import sys, json, time, threading
def beat():
    while True: open("beat","w").write(str(time.time())); time.sleep(.1)
threading.Thread(target=beat, daemon=True).start()
print("noise"); print(json.dumps({"rows":[{"text":"Click me","id":"hello","bar":.6,"right":"60%"},{"text":"Careful","color":"warn"}]}), flush=True)
for l in sys.stdin: open("clicked","w").write(json.loads(l)["id"])
''')
shutil.copytree(pathlib.Path(__file__).parent.parent / 'plugins/disks', pathlib.Path(home, 'plugins/disks'))
SEARCH = TARGET / 'release/search.exe'
if SEARCH.exists():   # built with: cd plugins/search && cargo build --release
    shutil.copytree(pathlib.Path(__file__).parent.parent / 'plugins/search', pathlib.Path(home, 'plugins/search'), ignore=shutil.ignore_patterns('src', 'search.exe'))
    shutil.copy(SEARCH, pathlib.Path(home, 'plugins/search')); env.update(DUCKDOCK_SEARCH_HOME=home, DUCKDOCK_SEARCH_ROOTS=home + '\\desktop')
pathlib.Path(home, 'plugins/bad').mkdir(); pathlib.Path(home, 'plugins/bad/plugin.json').write_text('{')
main = lambda: u.FindWindowW('DuckdockMainDev', None)
assert not main(), 'DUCKDOCK is already running'
view = u.FindWindowExW(u.FindWindowW('Progman', None), None, 'SHELLDLL_DefView', None)
def start():
    p = subprocess.Popen([EXE], env=env)
    for _ in range(50):
        time.sleep(.1)
        if main() and fences(): break
    time.sleep(1); return p
def fences(): return [h for h in every() if min(rect(h)[2:]) > 3]   # without the snap lines
def every():
    '''All at once: stepping from window to window goes wrong when their order changes meanwhile.'''
    out = []
    @C.WINFUNCTYPE(C.c_int, W.HWND, W.LPARAM)
    def add(h, _):
        b = C.create_unicode_buffer(40); u.GetClassNameW(W.HWND(h), b, 40)
        if b.value == 'DuckdockFenceDev': out.append(h)
        return 1
    u.EnumChildWindows(W.HWND(view), add, 0); return out
def rect(h): r = W.RECT(); u.GetWindowRect(h, C.byref(r)); return r.left, r.top, r.right - r.left, r.bottom - r.top
state = lambda: json.load(open(home + '/state.json', encoding='utf-8'))
def find(name):
    for f in state()['fences']:
        for i, t in enumerate(f['tabs']):
            if t['name'] == name: return f, i, t
def win(f): return next(h for h in fences() if rect(h)[:2] == (f['x'], f['y']))
pack = lambda x, y: (x & 0xffff) | (y & 0xffff) << 16
def at(x, y): u.SendMessageW(main(), 0x8009, 0, pack(x, y))
def drag(h, a, b):
    at(*a); u.SendMessageW(h, 0x201, 0, 0)
    for k in range(1, 9): at(*(a[i] + (b[i] - a[i]) * k // 8 for i in (0, 1))); u.SendMessageW(h, 0x200, 0, 0)
    u.SendMessageW(h, 0x202, 0, 0)
def carry(a, b, h=None):
    '''Drag whatever is at a to b.'''
    at(*a); h = h or under(a); u.SendMessageW(h, 0x201, 0, 0)
    for k in range(1, 7): at(*(a[i] + (b[i] - a[i]) * k // 6 for i in (0, 1))); u.SendMessageW(h, 0x200, 0, 0)
    u.SendMessageW(h, 0x202, 0, 0)
def under(p): return next(h for h in fences() for x, y, w, hh in [rect(h)] if x <= p[0] < x + w and y <= p[1] < y + hh)
def names(tab): return [os.path.basename(i) for i in find(tab)[2].get('items', [])]
def notes(): return [h for h in fences() if rect(h)[2] == 380]   # notes are this wide
def lines(): return [h for h in every() if u.IsWindowVisible(h) and min(rect(h)[2:]) <= 3]
def desk(k, a, b): u.SendMessageW(main(), 0x8003, k, pack(*a) | pack(*b) << 32)
RUN = r'Software\Microsoft\Windows\CurrentVersion\Run'; OFF = r'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
def task(): return subprocess.run(['schtasks', '/query', '/tn', 'DUCKDOCK test', '/xml'], capture_output=True).returncode == 0
def listed():
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN) as k: return bool(winreg.QueryValueEx(k, 'DUCKDOCK test'))
    except FileNotFoundError: return False
def autostart(): return task() and not listed()   # both would start it twice
def put(key, kind, value):
    import winreg
    with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, key, 0, winreg.KEY_SET_VALUE) as k:
        if value is not None: winreg.SetValueEx(k, 'DUCKDOCK test', 0, kind, value)
        else:
            try: winreg.DeleteValue(k, 'DUCKDOCK test')
            except FileNotFoundError: pass
def until(f, s=10):
    end = time.time() + s
    while time.time() < end:
        try:
            if f(): return True
        except Exception: pass
        time.sleep(.1)
    return False
def shot(h, name):
    if len(sys.argv) > 1: grab(h).save(os.path.join(sys.argv[1], name + '.png'))
def grab(h):
    from PIL import Image
    g = C.WinDLL('gdi32'); g.CreateCompatibleDC.restype = g.CreateCompatibleBitmap.restype = u.GetDC.restype = C.c_void_p
    for f in (g.CreateCompatibleDC, g.DeleteDC, g.DeleteObject): f.argtypes = [C.c_void_p]
    g.CreateCompatibleBitmap.argtypes = [C.c_void_p, C.c_int, C.c_int]; g.SelectObject.argtypes = [C.c_void_p] * 2
    g.GetBitmapBits.argtypes = [C.c_void_p, C.c_long, C.c_void_p]; u.PrintWindow.argtypes = [W.HWND, C.c_void_p, W.UINT]; u.ReleaseDC.argtypes = [W.HWND, C.c_void_p]
    _, _, w, hh = rect(h); s = u.GetDC(None); d = g.CreateCompatibleDC(s); b = g.CreateCompatibleBitmap(s, w, hh); g.SelectObject(d, b)
    u.PrintWindow(h, d, 2); buf = C.create_string_buffer(w * hh * 4); g.GetBitmapBits(b, len(buf), buf)
    g.DeleteDC(d); g.DeleteObject(b); u.ReleaseDC(None, s)
    return Image.frombuffer('RGB', (w, hh), buf.raw, 'raw', 'BGRX', 0, 1)
panel = lambda: u.FindWindowW('DuckdockSettingsDev', None)
def press(n):
    '''Reach control number n with the keyboard and press it. Numbers are from before the Groups page.'''
    press_now(n + (n >= 3))
def press_now(n):
    h = panel(); u.SendMessageW(h, 0x201, 0, pack(300, 10)); u.SendMessageW(h, 0x202, 0, 0)
    for _ in range(n + 1): u.SendMessageW(h, 0x100, 9, 0)
    u.SendMessageW(h, 0x100, 13, 0)
bad = 0
def check(name, ok):
    global bad; bad += not ok; print('ok  ' if ok else 'FAIL', name, flush=True)

def note_row(k):
    '''Click a row of the note.'''
    n = notes()[0]; x, y, _, _ = rect(n); at(x + 60, y + 35 + 4 + 22 * k + 11); u.SendMessageW(n, 0x201, 0, 0); u.SendMessageW(n, 0x202, 0, 0)
def note_is_clear():
    n = notes()[0]; x, y, w, hh = rect(n)
    return all(x >= a + c or a >= x + w or y >= b + d or b >= y + hh for h in fences() if h != n for a, b, c, d in [rect(h)])
def no_autostart():
    put(RUN, 1, None); put(OFF, 3, None)
    if task(): subprocess.run(['schtasks', '/delete', '/f', '/tn', 'DUCKDOCK test'], capture_output=True)
def again():
    '''After a restart by itself: the new process, once its fences are there.'''
    p.wait(10); until(lambda: main() and len(fences()) > 2, 15); time.sleep(1)
    pid = W.DWORD(); u.GetWindowThreadProcessId(W.HWND(main()), C.byref(pid)); return pid.value

no_autostart(); p = start()
try:
    u.RegisterWindowMessageW.argtypes = [W.LPCWSTR]; u.PostMessageW(main(), u.RegisterWindowMessageW('TaskbarCreated'), 0, 0)
    check('first start turns on starting with Windows', autostart()); check('and says hello', until(lambda: len(notes()) == 1, 3)); shot(notes()[0], '0-welcome'); check('without covering a fence', note_is_clear())
    note_row(3); check('the note opens settings', until(lambda: bool(panel()), 3)); u.SendMessageW(panel(), 0x100, 27, 0); check('and closes', not notes() and not panel())
    subprocess.run([EXE], env=env); check('starting it again opens settings', until(lambda: bool(panel()), 3)); u.SendMessageW(panel(), 0x100, 27, 0)
    total = sum(len(t.get('items', [])) for f in state()['fences'] for t in f['tabs'])
    f, _, _ = find('audio'); h = win(f)
    drag(h, (f['x'] + 300, f['y'] + 15), (f['x'] + 1100, f['y'] + 415))
    g = find('audio')[0]; check('drag title moves the fence', abs(g['x'] - f['x'] - 800) < 12 and abs(g['y'] - f['y'] - 400) < 12 and rect(h)[:2] == (g['x'], g['y']))
    drag(h, (g['x'] + g['w'] - 4, g['y'] + g['h'] - 4), (g['x'] + g['w'] - 204, g['y'] + g['h'] + 96))
    k = find('audio')[0]; check('drag corner resizes', (k['w'], k['h']) == (g['w'] - 200, g['h'] + 100))
    f, o = find('audio')[0], find('work')[0]; h = win(f)
    a, b = (f['x'] + 300, f['y'] + 15), (o['x'] + 300 + 5, o['y'] + o['h'] + 12 + 15 + 4)
    at(*a); u.SendMessageW(h, 0x201, 0, 0); at(a[0] + 50, a[1]); u.SendMessageW(h, 0x200, 0, 0); at(*b); u.SendMessageW(h, 0x200, 0, 0)
    f = rect(h); check('snapping shows lines', f[0] == o['x'] and f[1] == o['y'] + o['h'] + 12 and sorted(min(rect(l)[2:]) for l in lines()) == [2, 2])
    at(*a); u.SendMessageW(h, 0x200, 0, 0); u.SendMessageW(h, 0x202, 0, 0); left = [(h, rect(h), u.IsWindowVisible(h)) for h in lines()]; check(f'lines go away {left}', not left)
    k = find('audio')[0]; f, _, t = find('games'); item = t['items'][0]
    drag(win(f), (f['x'] + 50, f['y'] + 70), (k['x'] + 50, k['y'] + 70))
    check('drag icon to another fence', item in find('audio')[2]['items'] and item not in find('games')[2]['items'])
    h = win(f); at(f['x'] + 110, f['y'] + 15); u.SendMessageW(h, 0x201, 0, 0); u.SendMessageW(h, 0x202, 0, 0)
    check('click switches tab', find('games')[0]['cur'] == 1)
    f = find('video')[0]; h = win(f); at(f['x'] + 300, f['y'] + 15); u.SendMessageW(h, 0x203, 0, 0)
    check('double-click title rolls up', find('video')[0]['rolled'] and rect(h)[3] < 40)
    n = len(fences()); a, b = find('fpv')[0], find('video')[0]
    drag(win(b), (b['x'] + 300, b['y'] + 15), (a['x'] + 400, a['y'] + 15))
    check('drop title on title stacks tabs', len(find('fpv')[0]['tabs']) == 2 and len(fences()) == n - 1)
    desk(0, (1500, 900), (1500, 900)); check('double-click desktop hides', not any(map(u.IsWindowVisible, fences())))
    desk(0, (1500, 900), (1500, 900)); check('and shows again', all(map(u.IsWindowVisible, fences())))
    for k in (1, 1, 2): desk(k, (1500, 1000), (1900, 1250))
    new = find('new fence'); check('drawing creates a fence', bool(new) and (new[0]['w'], new[0]['h']) == (400, 250))
    old = every(); mouse = lambda kind, x, y: u.SendMessageW(main(), 0x800D, kind, pack(x, y)); mouse(0, 10, 20)
    for i in range(400): mouse(1, 1900 - i, 1000 - i)
    check('a big rectangle keeps up with a fast mouse', until(lambda: [rect(h) for h in every() if h not in old] == [(10, 20, 1491, 581)], .2))
    n = len(state()['fences']); mouse(2, 12, 21); time.sleep(.1); check('and goes away', not [h for h in every() if h not in old] and len(state()['fences']) == n)
    h = win(new[0])
    for c in '\b' * 9 + 'szkoła\r': u.SendMessageW(h, 0x102, ord(c), 0)
    check('rename with Polish letters', bool(find('szkoła')))
    check('no icon lost', total == sum(len(t.get('items', [])) for f in state()['fences'] for t in f['tabs']))
    lst = u.FindWindowExW(view, None, 'SysListView32', None); check('Windows icons hidden', not u.IsWindowVisible(lst))
    before, rects = state(), sorted(map(rect, fences()))
    u.PostMessageW(main(), 0x10, 0, 0); p.wait(5); time.sleep(.5)
    if u.FindWindowW('DuckdockMain', None): print('skip  quit brings Windows icons back (the real DUCKDOCK keeps them hidden)')
    else: check('quit brings Windows icons back', bool(u.IsWindowVisible(lst)))
    p = start(); check('same layout after restart', state() == before and sorted(map(rect, fences())) == rects)
    # Resizing in the layout where this was reported to go wrong.
    u.PostMessageW(main(), 0x10, 0, 0); p.wait(5); saved = state(); s = state()
    box = lambda id, n, *r: dict(zip('xywh', r), id=id, tabs=[{'name': n}])
    s['fences'] = [box(1, 'tools', 600, 600, 512, 224), box(12, 'disks', 1596, 12, 400, 250), box(13, 'telemetry', 2004, 12, 352, 288), box(14, 'clock', 980, 32, 319, 143)]
    json.dump(s, open(home + '/state.json', 'w', encoding='utf-8')); p = start()
    def corner(name, dx, dy):
        f = find(name)[0]; h = win(f); a = (f['x'] + f['w'] - 4, f['y'] + f['h'] - 4)
        at(*a); u.SendMessageW(h, 0x201, 0, 0); at(a[0] + dx, a[1] + dy); u.SendMessageW(h, 0x200, 0, 0); u.SendMessageW(h, 0x200, 0, 0); n = len(lines())
        u.SendMessageW(h, 0x202, 0, 0)
        f = find(name)[0]; return (f['w'], f['h']), n, h
    size, n, _ = corner('disks', -9, 33); left = [rect(l) for l in lines()]; check(f'resizing stops next to a fence and level with it {size} {n} {left}', size == (396, 288) and n == 2 and not left)
    size, n, _ = corner('clock', 40, 120); check('resizing stops level with a fence further away', size[1] == 268 and n >= 1)
    def side(name, sx, sy, dx, dy):
        f = find(name)[0]; h = win(f); x, y, w, hh = rect(h)
        a = ({-1: x + 1, 0: x + w // 2, 1: x + w - 2}[sx], {-1: y + 1, 0: y + hh // 2, 1: y + hh - 2}[sy])
        drag(h, a, (a[0] + dx, a[1] + dy)); f = find(name)[0]; now = (f['x'], f['y'], f['w'], f['h'])
        return (x, y, x + w, y + hh), (now[0], now[1], now[0] + now[2], now[1] + now[3]), rect(h) == now
    good = True
    for sx in (-1, 0, 1):
        for sy in (-1, 0, 1):
            if sx or sy:
                old, new, same = side('tools', sx, sy, sx * 60, sy * 60)
                good &= same and all((new[i] != old[i]) == moved for i, moved in enumerate((sx < 0, sy < 0, sx > 0, sy > 0)))
    check('every edge and corner resizes, the others stay', good)
    area = W.RECT(); u.SystemParametersInfoW(0x30, 0, C.byref(area), 0); bottom = area.bottom   # without the taskbar
    before = rect(win(find('tools')[0])); corner('tools', 0, 2000); now = rect(win(find('tools')[0]))
    check('resizing past the screen edge keeps the fence in place', now[:2] == before[:2] and now[1] + now[3] == bottom)
    u.PostMessageW(main(), 0x10, 0, 0); p.wait(5); json.dump(saved, open(home + '/state.json', 'w', encoding='utf-8')); p = start()

    u.SendMessageW(main(), 0x800A, 0, 0); check('settings window opens', bool(panel()))
    shot(panel(), '1-appearance')
    press(20); check('setting the accent', state()['accent'] == 'green'); press(21); check('accent changes', state()['accent'] == 'amber')
    press(20); press(8); check('icon style changes', state()['style'] == 'phosphor'); press(7)
    press(13); time.sleep(1.5); shot(panel(), '1b-icons-64'); check('icon size changes', state()['icon_size'] == 64); press(12)
    old, n = rect(panel()), len(fences()); press(17); time.sleep(.5); new = rect(panel()); shot(panel(), '1c-interface-115')
    check('interface size changes', state()['ui_size'] == 115 and abs(new[2] - old[2] * 1.15) < 3 and len(fences()) == n); press(16); time.sleep(.5); check('and back', rect(panel())[2:] == old[2:])
    press(2); press(8); check('grid turns on', state()['grid'] is True); time.sleep(.1); shot(panel(), '2-behaviour')
    f = find('audio')[0]; h = win(f)
    drag(h, (f['x'] + 200, f['y'] + 15), (f['x'] + 333, f['y'] + 105)); f = find('audio')[0]
    xs = [g['x'] for g in state()['fences'] if g['id'] != f['id']]
    check('moving lands on the grid', f['x'] % 16 == 0 and f['y'] % 16 == 0)
    drag(h, (f['x'] + f['w'] - 4, f['y'] + f['h'] - 4), (f['x'] + f['w'] + 85, f['y'] + f['h'] + 61)); f = find('audio')[0]
    check('resizing lands on the grid', (f['x'] + f['w']) % 16 == 0 and (f['y'] + f['h']) % 16 == 0)
    o = find('docs')[0]; e = (f['x'] + f['w'] - 4, f['y'] + f['h'] - 4)
    drag(h, e, (e[0] + o['w'] + 6 - f['w'], e[1] + o['h'] - 5 - f['h'])); f = find('audio')[0]
    check('size matches another fence', (f['w'], f['h']) == (o['w'], o['h']))
    press(7); check('size matching turns off', state()['snap_size'] is False); press(6)
    drag(h, (f['x'] + f['w'] - 4, f['y'] + f['h'] - 4), (f['x'] + f['w'] + 2, f['y'] + f['h'] + 2)); f = find('audio')[0]
    check('then only the grid counts', (f['x'] + f['w']) % 16 == 0 and (f['y'] + f['h']) % 16 == 0)
    press(6); was = autostart(); press(6 + 8 + 5); now = autostart(); press(6 + 8 + 5)
    press(6 + 4 + 5); n = len(state()['fences']); old = every(); desk(1, (1500, 1000), (1900, 1250))
    box = [h for h in every() if h not in old and rect(h) == (1500, 1000, 400, 250) and u.IsWindowVisible(h)]; check('the rectangle still shows', len(box) == 1); shot(box[0], 'draw-off'); desk(2, (1500, 1000), (1900, 1250)); time.sleep(.3)
    check('drawing fences can be turned off', state()['draw_fences'] is False and len(state()['fences']) == n and not lines()); press(6 + 4 + 5); check('and on again', state()['draw_fences'] is True)
    check('start with Windows off and on', was and not now and autostart())
    press(4); time.sleep(.1); shot(panel(), '4-rules'); n = len(state()['rules'])
    press(6 + 1); h2 = panel()
    for c in ', .żab, in:kum': u.SendMessageW(h2, 0x102, ord(c), 0)
    shot(h2, '4b-editing'); u.SendMessageW(h2, 0x100, 13, 0); r = state()['rules'][0]
    check('rule words can be edited', r['ext'] == ['żab'] and r['target'][-1] == 'kum' and 'minecraft' in r['name'])
    press(5); time.sleep(.1); check('plugins start off', state()['plugins'] == [])
    press(6); press(7); check('plugins turn on', sorted(state()['plugins']) == ['disks', 'probe'] and bool(find('probe')))
    check('plugin runs', until(lambda: (probe / 'beat').exists())); time.sleep(1.2); shot(panel(), '5-plugins')
    f = find('probe')[0]; h = win(f); shot(h, 'fence-probe'); shot(win(find('disks')[0]), 'fence-disks')
    at(f['x'] + 60, f['y'] + 50); u.SendMessageW(h, 0x201, 0, 0); u.SendMessageW(h, 0x202, 0, 0)
    check('plugin hears a click', until(lambda: (probe / 'clicked').read_text() == 'hello'))
    press(7); check('turning a plugin off removes its fence', not find('probe')); time.sleep(.3)
    t = (probe / 'beat').read_text(); time.sleep(.5); check('and ends it', t == (probe / 'beat').read_text()); press(7)
    if SEARCH.exists(): press(8); check('search turns on', bool(find('search')))
    press(0); check('settings close', not panel())
    u.PostMessageW(main(), 0x10, 0, 0); p.wait(5)
    second = pathlib.Path(home, 'second'); second.mkdir()
    s = state()
    for id, x, d in ((99, 1500, portal), (98, 1950, second)):
        s['fences'].append({'id': id, 'x': x, 'y': 1000, 'w': 420, 'h': 200, 'tabs': [{'name': d.name, 'list': True, 'folder': str(d)}]})
    json.dump(s, open(home + '/state.json', 'w', encoding='utf-8')); p = start(); time.sleep(.5)
    P, Q = (1560, 1053), (2000, 1150)   # first row of the first portal, empty space in the second
    h = win(find('shared')[0]); shot(h, 'fence-portal'); (portal / 'new.pdf').write_text('x'); time.sleep(7)
    check('portal files stay out of the saved state', not find('shared')[2].get('items'))
    # rows: sub, new, żaba
    carry((P[0], P[1] + 20), Q); check('portal to portal moves the file', until(lambda: (second / 'new.pdf').exists() and not (portal / 'new.pdf').exists()))
    time.sleep(3.5); carry((P[0], P[1] + 20), P); check('onto a subfolder moves it inside', until(lambda: (portal / 'sub/żaba.txt').exists() and not (portal / 'żaba.txt').exists()))
    f = find('audio')[0]; spot = (f['x'] + f['w'] - 60, f['y'] + f['h'] - 20); time.sleep(1)
    carry((Q[0], P[1]), spot); check('portal to fence puts it on the desktop', until(lambda: (desktop / 'new.pdf').exists() and not (second / 'new.pdf').exists()))
    check('and in the fence it was dropped on', until(lambda: 'new.pdf' in names('audio')) and 'new.pdf' not in names('docs'))
    def double(row): at(1560, 1053 + 20 * row); h = win(find('shared')[0]); u.SendMessageW(h, 0x203, 0, 0); u.SendMessageW(h, 0x202, 0, 0); time.sleep(.5)
    (portal / 'sub/deep').mkdir(); (portal / 'sub/deep/nuta.mid').write_text('x'); time.sleep(3.5)
    double(0); shot(win(find('shared')[0]), 'portal-1-inside'); double(1); shot(win(find('shared')[0]), 'portal-2-deeper')
    carry((1560, 1053 + 20), (1560, 1053))
    check('a file dropped on .. goes one folder up', until(lambda: (portal / 'sub/nuta.mid').exists() and not (portal / 'sub/deep/nuta.mid').exists()))
    double(0); double(0); shot(win(find('shared')[0]), 'portal-3-back')
    n = names('work'); f = find('work')[0]; carry((f['x'] + 50, f['y'] + 70), Q)
    check('fence to portal moves the file', n == ['Obsidian.txt'] and until(lambda: (second / 'Obsidian.txt').exists() and not (desktop / 'Obsidian.txt').exists() and names('work') == []))
    time.sleep(1.6); everything = sorted(x.name for x in pathlib.Path(home).rglob('*') if x.is_file() and x.parent in (desktop, portal, second, portal / 'sub'))
    check('every file still exists once', len(everything) == 15 and len(set(everything)) == 15)
    before = state(); carry(P, (P[0] + 60, P[1] + 100)); time.sleep(.5); check('dropping in the same folder does nothing', (portal / 'sub').is_dir() and state() == before)
    shot(win(find('second')[0]), 'fence-portal-after')
    # A program that ends at once by itself: rundll32 without arguments.
    shutil.copy(os.environ['WINDIR'] + '/System32/rundll32.exe', second / 'quiet.exe'); time.sleep(4)
    marked = lambda: u.SendMessageW(main(), 0x800C, 1, 0); h = win(find('second')[0]); row = (2000, 1073)
    def click(*m): at(*row); [u.SendMessageW(h, k, 0, 0) for k in m]
    click(0x201, 0x202); check('a click selects the icon', marked() == 1)
    u.SendMessageW(main(), 0x8006, 0, pack(*row)); check('a click in the same fence keeps it', marked() == 1)
    u.SendMessageW(main(), 0x8006, 0, pack(5, 1300)); check('a click elsewhere lets go of it', marked() == 0)
    click(0x201, 0x202, 0x203, 0x202); check('a started program does not stay selected', marked() == 0)
    if SEARCH.exists():
        f = find('search')[0]; h = win(f); at(f['x'] + 100, f['y'] + 55); u.SendMessageW(h, 0x201, 0, 0); u.SendMessageW(h, 0x202, 0, 0)
        for c in 'xyz\x7fBETAfl': u.SendMessageW(h, 0x102, ord(c), 0)
        typing = lambda: u.SendMessageW(main(), 0x800C, 0, 0) == 1
        check('typing in search', typing()); u.SendMessageW(main(), 0x8006, 0, pack(f['x'] + 20, f['y'] + 60)); time.sleep(.1)
        check('a click inside keeps it', typing()); u.SendMessageW(main(), 0x8006, 0, pack(5, 1300)); time.sleep(.1)
        check('a click anywhere else ends it', not typing()); u.SendMessageW(h, 0x201, 0, 0); u.SendMessageW(h, 0x202, 0, 0)
        time.sleep(1); shot(h, 'fence-search'); carry((f['x'] + 80, f['y'] + 82), Q, h)
        check('a search result can be dragged out', until(lambda: (second / 'Betaflight.txt').exists() and not (desktop / 'Betaflight.txt').exists()))
    u.SendMessageW(main(), 0x800A, 0, 0); press(3); time.sleep(.1); shot(panel(), '3-folders')
    press(7); check('portal removed, folder kept', not find('shared') and (portal / 'sub/żaba.txt').exists())
    press(5); time.sleep(.1); shot(panel(), '5b-usage')
    press_now(3); press_now(8); check('new group', len(state()['groups']) == 2)
    for c in '\b' * 12 + 'Muzyka\r': u.SendMessageW(panel(), 0x102 if c != '\r' else 0x100, ord(c), 0)
    check('group can be named', state()['groups'][1]['name'] == 'Muzyka')
    ids = [f['id'] for f in state()['fences']]; first = 7 + 3 + 1 + 1 + 1 + 8 + 1 + 3 + 2   # everything above the list of fences
    press_now(first + ids.index(find('audio')[0]['id'])); press_now(12 + 4)
    check('fence joins the group', find('audio')[0]['group'] == 1 and find('games')[0].get('group', 0) == 0)
    check('group has its own colour', state()['groups'][1]['color'] == [255, 140, 130]); time.sleep(.1); shot(panel(), '6-groups'); shot(win(find('audio')[0]), 'fence-group')
    h, o = win(find('audio')[0]), win(find('games')[0]); bright = lambda h: max(x[1] for x in grab(h).getextrema())
    press_now(first - 3); check('group set to disappear', state()['groups'][1]['idle'] == 'hide')
    check('visible while settings are open', bright(h) > 200); press_now(0)
    check('then it disappears, others stay', until(lambda: bright(h) < 10, 4) and bright(o) > 200)
    f = find('audio')[0]; at(f['x'] + 5, f['y'] + 5)
    # The real mouse is elsewhere, so Windows keeps reporting that it left: point again and again.
    check('pointing at it brings it back', until(lambda: [u.SendMessageW(h, 0x200, 0, 0), bright(h) > 200][1], 3))
    u.SendMessageW(main(), 0x800A, 0, 0); press_now(3)
    def fade_to(group, hits, left):
        '''Set a group to Fade, then move its slider with the arrow keys. `hits` = number of its Stay button.'''
        press_now(group); press_now(hits + 1); u.SendMessageW(panel(), 0x201, 0, pack(300, 10)); u.SendMessageW(panel(), 0x202, 0, 0)
        for _ in range(hits + 4): u.SendMessageW(panel(), 0x100, 9, 0)
        for _ in range(abs(left)): u.SendMessageW(panel(), 0x100, 0x25 if left > 0 else 0x27, 0)
    fade_to(7, 21, -9); fade_to(8, 22, 3); lv = [g['faded'] for g in state()['groups']]; shot(panel(), '6b-fade')
    check(f'two groups keep their own fade level {lv}', lv == [80, 20] and all(g['idle'] == 'fade' for g in state()['groups']))
    press_now(0); at(5, 1300)
    u.SendMessageW(h, 0x2A3, 0, 0)
    check('and look different on the desktop', until(lambda: [u.SendMessageW(main(), 0x800B, find(n)[0]['id'], 0) for n in ('games', 'audio')] == [80, 20], 5))
    u.SendMessageW(main(), 0x800A, 0, 0); press_now(3); press_now(8); press_now(11); check('removing a group keeps its fences', len(state()['groups']) == 1 and find('audio')[0]['group'] == 0)
    # an update, from a pretend release next to this test
    rel = pathlib.Path(home, 'release.exe'); shutil.copy(EXE, rel)
    import hashlib
    feed = {'tag_name': 'v9.9.9', 'body': '## 9.9.9\n- **Ducks** can fly\n- Faster ponds\nnot listed', 'assets': [{'name': 'duckdock.exe', 'url': rel.as_uri(), 'size': rel.stat().st_size, 'digest': 'sha256:' + hashlib.sha256(rel.read_bytes()).hexdigest()}]}
    json.dump(feed, open(home + '/feed.json', 'w'))
    g = 5 * state()['grid']   # the grid adds five buttons above
    f = find('docs')[0]; drag(win(f), (f['x'] + 200, f['y'] + 15), (area.right - f['w'] - 12 + 200, area.top + 12 + 15)); f = find('docs')[0]
    check('a fence stands where notes usually go', f['x'] + f['w'] > area.right - 100 and f['y'] < area.top + 40)
    press_now(2); press_now(17 + g); check('update check finds the new version', until(lambda: find('update') is not None or bool(notes()), 10))
    check('and downloads it, checked', until(lambda: pathlib.Path(home, 'duckdock.new.exe').exists(), 15))
    n = notes(); shot(n[0], 'update-note') if n else None
    check('a note on the desktop says so', len(n) == 1 and not any(f.get('note') for f in state()['fences']))
    check('the update note covers no fence', note_is_clear())
    note_row(4)
    check('"later" closes it', until(lambda: not notes(), 3))
    press_now(2); press_now(16 + g); check('automatic updates can be turned off', state()['auto_update'] is False)
    time.sleep(.1); shot(panel(), '7-restart'); press_now(17 + g); pid = again(); check('restart from settings', pid not in (0, p.pid) and not panel())
    os.remove(pathlib.Path(home, 'duckdock.new.exe')); at(5, 1300); u.SendMessageW(main(), 0x800A, 0, 0); press_now(2); press_now(17 + g)
    check('then it only tells about the update', until(lambda: bool(notes()), 10) and not pathlib.Path(home, 'duckdock.new.exe').exists())
    shot(panel(), '7b-update'); old = pid; press_now(17 + g); check('update and restart in one click', until(lambda: pathlib.Path(home, 'duckdock.new.exe').exists(), 15) and until(lambda: again() not in (0, old), 15))
    check('no welcome after that', not notes()); subprocess.run(['taskkill', '/f', '/pid', str(again())], capture_output=True); time.sleep(1); t = (probe / 'beat').read_text(); time.sleep(.5)
    check('a killed app takes its plugins along', t == (probe / 'beat').read_text())
    # Older versions used the list of startup programs.
    def next_start(): u.PostMessageW(main(), 0x10, 0, 0); p.wait(5); return start()
    no_autostart(); p = start(); check('stays off when it was turned off', not task() and not listed())
    put(RUN, 1, 'old'); p = next_start(); check('moves on from the old startup list', until(autostart, 5))
    no_autostart(); put(RUN, 1, 'old'); put(OFF, 3, bytes([3] + [0] * 11)); p = next_start(); check('but not when Task Manager turned it off', not task() and listed())
finally:
    if main(): u.PostMessageW(main(), 0x10, 0, 0)
    try: p.wait(5)
    except subprocess.TimeoutExpired: p.kill()
    no_autostart()
sys.exit(bad)
