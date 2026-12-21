"""Makes the pictures in docs/ from a test build with an invented desktop, so nothing personal shows.

    cargo build; python tools/package.py; python tools/screenshot.py [hero] [pink] [features] [clocks]

It photographs only DUCKDOCK's own windows and puts them together, so other programs and the
real desktop never appear. Needs Python with Pillow and a 3440x1440 screen.
"""
import ctypes as C, json, os, pathlib, shutil, subprocess, sys, time
from ctypes import wintypes as W
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOCS = ROOT / 'docs'
TARGET = pathlib.Path(json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--no-deps'], cwd=ROOT, capture_output=True, text=True, check=True).stdout)['target_directory'])
u, g = C.WinDLL('user32'), C.WinDLL('gdi32')
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.FindWindowW.restype = u.FindWindowExW.restype = W.HWND
u.FindWindowExW.argtypes = [W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR]
u.PostMessageW.argtypes = u.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
g.CreateCompatibleDC.restype = g.CreateCompatibleBitmap.restype = u.GetDC.restype = C.c_void_p
g.CreateCompatibleDC.argtypes = [C.c_void_p]; g.CreateCompatibleBitmap.argtypes = [C.c_void_p, C.c_int, C.c_int]
g.SelectObject.argtypes = [C.c_void_p] * 2; g.GetBitmapBits.argtypes = [C.c_void_p, C.c_long, C.c_void_p]
g.DeleteDC.argtypes = g.DeleteObject.argtypes = [C.c_void_p]; u.ReleaseDC.argtypes = [W.HWND, C.c_void_p]
u.PrintWindow.argtypes = [W.HWND, C.c_void_p, W.UINT]

def rect(h):
    r = W.RECT(); u.GetWindowRect(h, C.byref(r)); return r.left, r.top, r.right - r.left, r.bottom - r.top
def grab(h):
    _, _, w, hh = rect(h); s = u.GetDC(None); d = g.CreateCompatibleDC(s); b = g.CreateCompatibleBitmap(s, w, hh); g.SelectObject(d, b)
    u.PrintWindow(h, d, 2); buf = C.create_string_buffer(w * hh * 4); g.GetBitmapBits(b, len(buf), buf)
    g.DeleteDC(d); g.DeleteObject(b); u.ReleaseDC(None, s)
    return Image.frombuffer('RGB', (w, hh), buf.raw, 'raw', 'BGRX', 0, 1)
def mine(parent, cls, pid):
    out, h = [], None
    while h := u.FindWindowExW(parent, h, cls, None):
        q = W.DWORD(); u.GetWindowThreadProcessId(W.HWND(h), C.byref(q))
        if q.value == pid: out.append(h)
    return out

# Paths can show up in pictures, so this is not inside anyone's own folder.
HOME = pathlib.Path(os.environ['PUBLIC'], 'duckdock-demo')
DESK, MUSIC = HOME / 'desktop', HOME / 'music'
APPS = {'Notepad': 'notepad.exe', 'Paint': 'mspaint.exe', 'Calculator': 'calc.exe', 'Command Prompt': 'cmd.exe', 'Task Manager': 'taskmgr.exe',
        'Registry Editor': 'regedit.exe', 'Character Map': 'charmap.exe', 'Snipping Tool': 'SnippingTool.exe', 'Remote Desktop': 'mstsc.exe', 'Magnifier': 'magnify.exe'}
def furnish():
    assert not HOME.exists(), f'{HOME} is in the way'
    DESK.mkdir(parents=True)
    make = ';'.join(f"$s=$w.CreateShortcut('{DESK / n}.lnk');$s.TargetPath='C:\\Windows\\System32\\{t}';$s.Save()" for n, t in APPS.items())
    subprocess.run(['powershell', '-NoProfile', '-Command', '$w=New-Object -ComObject WScript.Shell;' + make], check=True)
    for n in ('Project notes.txt', 'Budget 2027.xlsx', 'Trip photos.zip', 'Invoice 0042.pdf'): (DESK / n).write_text('x')
    for d in ('Albums/Night Swim', 'Albums/Paper Boats', 'Albums/Pond Life', 'Demos', 'Loops'): (MUSIC / d).mkdir(parents=True)
    for n in ('01 First light.mp3', '02 Reeds.mp3', '03 Duck and cover.mp3', '04 Ripples.mp3', 'cover.png', 'duck lyrics.txt'): (MUSIC / 'Albums/Pond Life' / n).write_text('x')
    for n in ('duck beat 90 bpm.wav', 'duck beat 140 bpm.wav'): (MUSIC / 'Loops' / n).write_text('x')

    # Believable sizes for the lists. Always the same ones.
    for k, f in enumerate(sorted(f for f in HOME.rglob('*') if f.is_file() and f.suffix != '.lnk')):
        kb = {'.mp3': 5200, '.wav': 8900, '.zip': 7400, '.png': 340, '.pdf': 88, '.xlsx': 23}.get(f.suffix, 3)
        os.truncate(f, kb * 1024 + kb * 97 * (k + 1) % 9973)

items = lambda *n: [str(DESK / x) for x in n]
fence = lambda id, x, y, w, h, *tabs, **k: dict(id=id, x=x, y=y, w=w, h=h, tabs=list(tabs), **k)
tab = lambda name, items=(), **k: dict(name=name, items=list(items), **k)
plug = lambda name: tab(name, plugin=name)
TOOLS = tab('tools', items('Notepad.lnk', 'Paint.lnk', 'Calculator.lnk', 'Command Prompt.lnk', 'Task Manager.lnk', 'Registry Editor.lnk', 'Character Map.lnk', 'Snipping Tool.lnk'))
MORE = tab('more', items('Remote Desktop.lnk', 'Magnifier.lnk'))
PAPERS = tab('docs', items('Project notes.txt', 'Budget 2027.xlsx', 'Trip photos.zip', 'Invoice 0042.pdf'), list=True)
GROUPS = [dict(id=0, name='Default'), dict(id=1, name='Work', color=[255, 160, 214]), dict(id=2, name='Music', color=[255, 207, 112]), dict(id=3, name='Search', color=[155, 231, 255])]

class Run:
    """One start of the test build with this state."""
    def __init__(self, fences, plugins=(), wait=5, clocks={}, **look):
        shutil.rmtree(HOME / 'plugins', ignore_errors=True)
        for n in {p.split('-')[0] for p in plugins}:
            shutil.copytree(ROOT / 'plugins' / n, HOME / 'plugins' / n, ignore=shutil.ignore_patterns('city.txt', 'style.txt', '*.py', 'src'))
        for n, style in clocks.items():
            if n != 'clock': shutil.copytree(HOME / 'plugins/clock', HOME / 'plugins' / n)
            (HOME / 'plugins' / n / 'style.txt').write_text(style)
        if 'weather' in plugins: (HOME / 'plugins/weather/city.txt').write_text('Kraków', encoding='utf-8')
        state = dict(dict(style='pixel', accent='green', wallpaper='still', scene='duck', groups=GROUPS, auto_update=False), plugins=[p for p in plugins if any(t.get('plugin') == p for f in fences for t in f['tabs'])] + [c for c in clocks if c not in plugins], fences=fences, **look)
        (HOME / 'state.json').write_text(json.dumps(state), encoding='utf-8')
        env = dict(os.environ, DUCKDOCK_HOME=str(HOME), DUCKDOCK_DESKTOP=str(DESK), DUCKDOCK_SEARCH_HOME=str(HOME), DUCKDOCK_SEARCH_ROOTS=str(MUSIC), DUCKDOCK_UPDATE_FEED=str(HOME / 'none.json'))
        self.p = subprocess.Popen([TARGET / 'debug/duckdock.exe'], env=env)
        self.wait = wait
    def __enter__(self):
        time.sleep(self.wait)
        self.pm = u.FindWindowW('Progman', None); self.view = u.FindWindowExW(self.pm, None, 'SHELLDLL_DefView', None)
        self.main = u.FindWindowW('DuckdockMainDev', None); self.at(5, 1300); return self
    def __exit__(self, *_):
        u.PostMessageW(self.main, 0x10, 0, 0); self.p.wait(8)
    def at(self, x, y): u.SendMessageW(self.main, 0x8009, 0, (x & 0xffff) | (y & 0xffff) << 16)
    def fences(self): return [h for h in mine(self.view, 'DuckdockFenceDev', self.p.pid) if min(rect(h)[2:]) > 3]
    def under(self, x, y): return next(h for h in self.fences() for a, b, w, hh in [rect(h)] if a <= x < a + w and b <= y < b + hh)
    def pond(self): return next(h for h in mine(self.pm, 'DuckdockPond', self.p.pid) if rect(h)[:2] == (0, 0))
    def double(self, x, y): self.at(x, y); h = self.under(x, y); u.SendMessageW(h, 0x203, 0, 0); u.SendMessageW(h, 0x202, 0, 0); time.sleep(1)
    def type(self, x, y, text):
        self.at(x, y); h = self.under(x, y); u.SendMessageW(h, 0x201, 0, 0); u.SendMessageW(h, 0x202, 0, 0)
        for c in text: u.SendMessageW(h, 0x102, ord(c), 0)
        time.sleep(1.5)
    def shot(self):
        while time.time() % 2 > .6 or time.time() % 2 < .4: time.sleep(.05)   # the colon of the clock is lit in even seconds
        im = grab(self.pond())
        for h in self.fences(): im.paste(grab(h), rect(h)[:2])
        return im
def save(im, name, colors=256):
    im.quantize(colors, dither=Image.Dither.NONE).save(DOCS / name, optimize=True); print(name, im.size, (DOCS / name).stat().st_size // 1024, 'KB', flush=True)

def hero():
    f = [fence(1, 930, 330, 360, 150, plug('clock')), fence(2, 930, 492, 360, 272, plug('weather')), fence(3, 2448, 330, 360, 310, plug('telemetry')),
         fence(4, 2448, 652, 360, 214, TOOLS, MORE), fence(5, 930, 776, 360, 156, PAPERS, group=1)]
    with Run(f, ['clock', 'weather', 'telemetry'], 9, wallpaper='animated') as r:
        save(r.shot().crop((900, 300, 2840, 1190)), 'screenshot.png')
        # The duck on its pond, one picture dot = four screen pixels. No scanlines: they would flicker when scaled.
        x, y, w, hh = 1400, 400, 920, 700; frames, t = [], time.time()
        for k in range(48):
            frames.append(grab(r.pond()).crop((x, y, x + w, y + hh)).resize((w // 4, hh // 4), Image.Resampling.NEAREST).resize((w // 2, hh // 2), Image.Resampling.NEAREST))
            time.sleep(max(0, t + (k + 1) * .125 - time.time()))
        assert len({f.tobytes() for f in frames}) > 10, 'the duck stands still: windows cover the main screen, or the PC is locked'
        pal = frames[0].quantize(16); frames = [i.quantize(palette=pal, dither=Image.Dither.NONE) for i in frames]
        frames[0].save(DOCS / 'duck.gif', save_all=True, append_images=frames[1:], duration=125, loop=0); print('duck.gif', (DOCS / 'duck.gif').stat().st_size // 1024, 'KB')
def pink():
    f = [fence(1, 390, 790, 480, 272, plug('clock')), fence(2, 882, 790, 400, 272, plug('weather')), fence(4, 390, 1074, 480, 214, TOOLS, MORE), fence(5, 882, 1074, 400, 214, PAPERS)]
    with Run(f, ['clock', 'weather'], 7, clocks={'clock': 'dots'}, accent='pink', scene='corner') as r:
        save(r.shot().crop((0, 760, 1312, 1390)), 'pink.png')
def features():
    f = [fence(1, 1000, 300, 470, 250, tab('music', folder=str(MUSIC), list=True), group=2), fence(2, 1500, 300, 560, 250, plug('search'), group=3), fence(3, 2090, 300, 460, 250, TOOLS, PAPERS, MORE, group=1)]
    with Run(f, ['search'], 6, scene='clean') as r:
        r.double(1100, 300 + 35 + 18); r.at(1100, 300 + 35 + 18 + 60); r.double(1100, 300 + 35 + 18 + 60)
        r.type(1700, 300 + 52, 'duck'); im = r.shot()
        for name, x, w in (('portal', 1000, 470), ('search', 1500, 560), ('groups', 2090, 460)): save(im.crop((x - 14, 286, x + w + 14, 564)), name + '.png')
        u.SendMessageW(r.main, 0x800A, 0, 0); time.sleep(.5); save(grab(u.FindWindowW('DuckdockSettingsDev', None)), 'settings.png')
def clocks():
    names = ['ascii', 'digits', 'solid', 'dots', 'bars', 'words']
    f = [fence(i + 1, 1000 + i % 3 * 462, 300 + i // 3 * 232, 450, 220, tab(n, plugin=n)) for i, n in enumerate(names)]
    with Run(f, ['clock'], 5, clocks={n: n for n in names}, scene='clean') as r:
        save(r.shot().crop((986, 286, 986 + 3 * 462 + 16, 286 + 2 * 232 + 16)), 'clocks.png')

DOCS.mkdir(exist_ok=True); furnish()
try:
    for name in sys.argv[1:] or ('hero', 'pink', 'features', 'clocks'): globals()[name]()
finally:
    shutil.rmtree(HOME, ignore_errors=True)
