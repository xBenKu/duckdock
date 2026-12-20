"""Makes docs/screenshot.png from a test build with an invented desktop, so nothing personal shows.

    cargo build; python tools/package.py; python tools/screenshot.py

It photographs only DUCKDOCK's own windows and puts them together, so other programs and the
real desktop never appear. Needs Python with Pillow, and a running DUCKDOCK must not cover the spot.
"""
import ctypes as C, json, os, pathlib, shutil, subprocess, tempfile, time
from ctypes import wintypes as W
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = pathlib.Path(json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--no-deps'], cwd=ROOT, capture_output=True, text=True, check=True).stdout)['target_directory'])
u, g = C.WinDLL('user32'), C.WinDLL('gdi32')
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.FindWindowW.restype = u.FindWindowExW.restype = W.HWND
u.FindWindowExW.argtypes = [W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR]
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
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

home = pathlib.Path(tempfile.mkdtemp(prefix='duckdock-shot-'))
desk = home / 'desktop'; desk.mkdir()
apps = {'Notepad': 'notepad.exe', 'Paint': 'mspaint.exe', 'Calculator': 'calc.exe', 'Command Prompt': 'cmd.exe', 'Task Manager': 'taskmgr.exe',
        'Registry Editor': 'regedit.exe', 'Character Map': 'charmap.exe', 'Snipping Tool': 'SnippingTool.exe', 'Remote Desktop': 'mstsc.exe', 'Magnifier': 'magnify.exe'}
make = ';'.join(f"$s=$w.CreateShortcut('{desk / n}.lnk');$s.TargetPath='C:\\Windows\\System32\\{t}';$s.Save()" for n, t in apps.items())
subprocess.run(['powershell', '-NoProfile', '-Command', '$w=New-Object -ComObject WScript.Shell;' + make], check=True)
for n in ('Project notes.txt', 'Budget 2027.xlsx', 'Trip photos.zip', 'Invoice 0042.pdf'):
    (desk / n).write_text('x')
for n in ('clock', 'weather', 'telemetry'):
    shutil.copytree(ROOT / 'plugins' / n, home / 'plugins' / n, ignore=shutil.ignore_patterns('city.txt', '*.py'))
(home / 'plugins/weather/city.txt').write_text('Kraków', encoding='utf-8')
items = lambda *n: [str(desk / x) for x in n]
fence = lambda id, x, y, w, h, *tabs, **k: dict(id=id, x=x, y=y, w=w, h=h, tabs=list(tabs), **k)
tab = lambda name, items=(), **k: dict(name=name, items=list(items), **k)
state = dict(style='pixel', accent='green', wallpaper='still', scene='duck', snap=True, plugins=['clock', 'weather', 'telemetry'], groups=[
    dict(id=0, name='Default'), dict(id=1, name='Work', color=[255, 160, 214])], fences=[
    fence(1, 930, 330, 360, 150, tab('clock', plugin='clock')),
    fence(2, 930, 492, 360, 272, tab('weather', plugin='weather')),
    fence(3, 2448, 330, 360, 288, tab('telemetry', plugin='telemetry')),
    fence(4, 2448, 630, 360, 214, tab('tools', items('Notepad.lnk', 'Paint.lnk', 'Calculator.lnk', 'Command Prompt.lnk', 'Task Manager.lnk', 'Registry Editor.lnk', 'Character Map.lnk', 'Snipping Tool.lnk')), tab('more', items('Remote Desktop.lnk', 'Magnifier.lnk'))),
    fence(5, 930, 776, 360, 138, tab('docs', items('Project notes.txt', 'Budget 2027.xlsx', 'Trip photos.zip', 'Invoice 0042.pdf'), list=True), group=1)])
json.dump(state, open(home / 'state.json', 'w', encoding='utf-8'))
env = dict(os.environ, DUCKDOCK_HOME=str(home), DUCKDOCK_DESKTOP=str(desk))
p = subprocess.Popen([TARGET / 'debug/duckdock.exe'], env=env)
try:
    time.sleep(10)  # icons, the weather and two telemetry readings
    pm = u.FindWindowW('Progman', None)
    view = u.FindWindowExW(pm, None, 'SHELLDLL_DefView', None)
    pond = next(h for h in mine(pm, 'DuckdockPond', p.pid) if rect(h)[:2] == (0, 0))
    shot = grab(pond)
    for h in mine(view, 'DuckdockFenceDev', p.pid):
        x, y, w, hh = rect(h)
        if min(w, hh) > 3:
            shot.paste(grab(h), (x, y))
    crop = shot.crop((900, 300, 2840, 1190))
    (ROOT / 'docs').mkdir(exist_ok=True)
    crop.save(ROOT / 'docs/screenshot.png', optimize=True)
    print('docs/screenshot.png', crop.size)
finally:
    u.PostMessageW(u.FindWindowW('DuckdockMainDev', None), 0x10, 0, 0)
    p.wait(5)
    shutil.rmtree(home, ignore_errors=True)
