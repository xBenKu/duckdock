"""Builds everything and makes the package to send or to attach to a release.

    python tools/package.py

Result: dist/DUCKDOCK-<version>.zip, and next to it the single programs for a GitHub release.
The plugin programs are also copied into plugins/*/, so tests and DUCKDOCK in this folder use them.
"""
import json, os, pathlib, re, shutil, subprocess, sys, zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = pathlib.Path(json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--no-deps'], cwd=ROOT, capture_output=True, text=True, check=True).stdout)['target_directory'])
OUT = TARGET / 'release'
# Programs remember where their source was. Keep the user's name and folders out of them.
os.environ['RUSTFLAGS'] = f'--remap-path-prefix={pathlib.Path.home()}=~ --remap-path-prefix={ROOT}=duckdock'
VERSION = re.search(r'^version = "(.+)"', (ROOT / 'Cargo.toml').read_text(), re.M)[1]
PLUGINS = {'clock': 'native', 'disks': 'native', 'telemetry': 'native', 'weather': 'native', 'search': 'search'}
READ_ME = """DUCKDOCK {v}

1. Unzip this folder anywhere. Nothing to install.
2. Start duckdock.exe. If Windows says it protected your PC: "More info", then "Run anyway".
3. Your icons appear in fences on the desktop. Click the duck in the tray for settings
   (or start duckdock.exe again), right-click it for the menu.
4. Turn on plugins in Settings > Plugins: clock, weather, disks, telemetry and search.
   Weather: click it, write your city on the first line of the file, and save.
   Clock: click it to change its style.
5. DUCKDOCK starts with Windows. Settings > Behaviour > "Start with Windows" turns that off.

To quit: right-click the duck > Quit. Your normal desktop icons come back.
To remove it: turn off "Start with Windows", quit, and delete the folder.
Settings are kept in %APPDATA%\\DUCKDOCK. You can move the program's folder:
start it once from the new place.

https://github.com/xBenKu/duckdock
"""

def run(cmd, cwd):
    print('>', ' '.join(cmd), flush=True)
    subprocess.run(cmd, cwd=cwd, check=True)

def main():
    for crate in [ROOT] + [ROOT / 'plugins' / c for c in sorted(set(PLUGINS.values()))]:
        run(['cargo', 'build', '--release', '--target-dir', str(TARGET)], crate)
    dist = ROOT / 'dist'
    pack = dist / f'DUCKDOCK-{VERSION}'
    shutil.rmtree(pack, ignore_errors=True)
    (pack / 'plugins').mkdir(parents=True)
    shutil.copy(OUT / 'duckdock.exe', pack)
    (pack / 'README.txt').write_text(READ_ME.format(v=VERSION), encoding='utf-8-sig')
    shutil.copy(ROOT / 'assets/OFL.txt', pack / 'FONT-LICENSE.txt')
    for name in PLUGINS:
        exe = OUT / f'{name}.exe'
        shutil.copy(exe, ROOT / 'plugins' / name)          # for use from this folder
        (pack / 'plugins' / name).mkdir()
        shutil.copy(ROOT / 'plugins' / name / 'plugin.json', pack / 'plugins' / name)
        shutil.copy(exe, pack / 'plugins' / name)
    shutil.copy(ROOT / 'plugins/README.md', pack / 'plugins')
    archive = dist / f'DUCKDOCK-{VERSION}.zip'
    with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in sorted(pack.rglob('*')):
            z.write(f, f.relative_to(dist))
    # The single files a release needs for updates.
    single = dist / 'release'
    shutil.rmtree(single, ignore_errors=True)
    single.mkdir()
    for f in ['duckdock.exe'] + [f'{n}.exe' for n in PLUGINS]:
        shutil.copy(OUT / f, single)
    home = str(pathlib.Path.home()).encode()
    for f in single.iterdir():
        assert home not in f.read_bytes() and home.split(b'\\')[-1] not in f.read_bytes(), f'{f.name} still names this computer'
    print(f'\n{archive}  {archive.stat().st_size // 1024} KB')
    for f in sorted(single.iterdir()):
        print(f'{f}  {f.stat().st_size // 1024} KB')

if __name__ == '__main__':
    sys.exit(main())
