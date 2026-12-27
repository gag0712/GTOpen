#!/usr/bin/env python3
"""Build the installable GTOpen for the computer this runs on.

    python3 tools/package/build.py            # macOS: GTOpen.app and a .dmg
    python  tools\\package\\build.py            # Windows: a setup .exe (Inno Setup 6)

Results go to target/package/. .github/workflows/package.yml runs this on
GitHub's machines; docs/packages.md describes what is in a package and why.
Only files that are committed to Git can get into a package, so charts in
cache/rangelab and anything in saves/ cannot.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'target' / 'package'
BUILD = ROOT / 'target' / 'package-build'

# What the server reads while it runs, as Git path patterns. Everything else
# it needs is compiled in. A new shipped net or data file goes in this list
# (tools/package/smoke.py checks that every shipped net is there).
ASSETS = [
    'CHANGELOG.md',
    'web/index.html',
    'web/css/*',
    'web/js/*',
    ':(glob)docs/*.md',
    ':(glob)cache/leaf_net_*.bin',
    'cache/archetypes.json',
    'cache/preflop_eq169_exact.bin',
    'cache/preflop_eq169x3_exact.bin',
    'cache/realization_fit.json',
]
# Checked again on the finished package.
NEVER = ('rangelab', 'saves', 'research', '.git')

MAC_TARGET = 'aarch64-apple-darwin'
WIN_TARGET = 'x86_64-pc-windows-msvc'
MAC_MINIMUM = '11.0'

# NVIDIA's compilers for what a card runs, from PyPI, and the card families
# each compiles for: cards of a family use the newest file that is not newer
# than themselves. The older compiler says the same as the newest one for the
# cards both know, in a form that drivers from 2024 take; the cards
# from 120 on (RTX 50 series) need the newer one. See docs/packages.md.
NVRTC = [
    ('12.4.127', 'a961b2f1d5f17b14867c619ceb99ef6fcec12e46612711bcec78eb05068a60ec', (61, 75)),
    ('12.8.93', '7a4b6b2904850fe78e0bd179c4b655c404d4bb799ef03ddc60804247099ae909', (120,)),
]


def run(*command, **kw):
    print('+', ' '.join(str(c) for c in command), flush=True)
    return subprocess.run([str(c) for c in command], check=True, **kw)


def output(*command):
    return subprocess.run([str(c) for c in command], check=True, cwd=ROOT,
                          stdout=subprocess.PIPE).stdout.decode()


def version():
    """The newest entry of CHANGELOG.md, as crates/server/src/version.rs reads it."""
    text = (ROOT / 'CHANGELOG.md').read_text(encoding='utf-8')
    found = re.search(r'^## (\d+\.\d+\.\d+) - \d{4}-\d{2}-\d{2}\s*$', text, re.M)
    if not found:
        sys.exit('CHANGELOG.md has no release heading')
    return found[1]


def private_paths():
    """Folders of the computer that builds, and what they are called instead."""
    cargo = Path(os.environ.get('CARGO_HOME') or Path.home() / '.cargo')
    # rustc takes the last one that fits
    return [(Path.home(), '/home'), (cargo, '/cargo'), (ROOT, '/gtopen')]


def cargo_build(package, target, cpu, *more):
    """Build for every processor of a kind, not for the one that builds."""
    flags = ['-C', f'target-cpu={cpu}', '-C', 'strip=symbols']
    for path, name in private_paths():
        flags.append(f'--remap-path-prefix={path}={name}')
    if target == WIN_TARGET:
        # Nothing else to install: no Visual C++ runtime needed.
        flags += ['-C', 'target-feature=+crt-static']
    env = os.environ.copy()
    env.pop('RUSTFLAGS', None)
    # replaces the target-cpu=native of .cargo/config.toml
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    folder = BUILD / cpu
    env['CARGO_TARGET_DIR'] = str(folder)
    if target == MAC_TARGET:
        env['MACOSX_DEPLOYMENT_TARGET'] = MAC_MINIMUM
    run('cargo', 'build', '--release', '--locked', '-p', package, '--target', target, *more,
        cwd=ROOT, env=env)
    return folder / target / 'release'


def copy_assets(to):
    names = output('git', 'ls-files', '-z', '--', *ASSETS).split('\0')
    names = [n for n in names if n]
    for pattern in ASSETS:
        if not output('git', 'ls-files', '--', pattern).strip():
            sys.exit(f'no committed file fits {pattern}')
    left_out = output('git', 'ls-files', '--others', '--exclude-standard', '--', *ASSETS).split()
    if left_out:
        sys.exit('not in Git yet, so they would be missing from the package (git add them): '
                 + ' '.join(left_out))
    for name in names:
        (to / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, to / name)


def card_programs(server, to):
    """What an NVIDIA card runs, compiled. A player then needs the card's driver
    and nothing else, and no file of NVIDIA's is in the package."""
    for number, sha256, families in NVRTC:
        compiler = BUILD / f'nvrtc-{number}'
        library = compiler / 'nvidia/cuda_nvrtc/bin'
        if not library.is_dir():
            wanted = BUILD / f'nvrtc-{number}.txt'
            wanted.write_text(f'nvidia-cuda-nvrtc-cu12=={number} --hash=sha256:{sha256}\n')
            run(sys.executable, '-m', 'pip', 'install', '--no-deps', '--only-binary', ':all:',
                '--require-hashes', '--target', compiler, '-r', wanted)
        env = dict(os.environ, PATH=os.pathsep.join([str(library), os.environ['PATH']]))
        run(server, '--write-card-programs', to, *families, cwd=ROOT, env=env)
        for family in families:
            made = list(to.glob(f'compute_{family}-*.ptx'))
            if not made or not all(f'V{number}' in f.read_text() for f in made):
                sys.exit(f'the card programs for {family} are not from nvrtc {number}')


# Projects whose crates come without their license file: the project's own copy.
LICENSES = {'https://github.com/madsmtm/objc2': ROOT / 'tools/package/objc2-license.txt'}


def notices(target, to, *more):
    """The licenses of what is compiled into the programs."""
    meta = json.loads(output('cargo', 'metadata', '--format-version', '1', '--locked',
                             '--filter-platform', target, *more))
    packages = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    own = set(meta['workspace_members'])
    todo = [i for i in own if packages[i]['name'] in ('server', 'launcher')]
    linked = set()
    while todo:
        i = todo.pop()
        if i in linked:
            continue
        linked.add(i)
        for dep in nodes[i]['deps']:
            if any(kind['kind'] is None for kind in dep['dep_kinds']):
                todo.append(dep['pkg'])
    texts = {}
    for i in sorted(linked - own, key=lambda i: packages[i]['name']):
        package = packages[i]
        folder = Path(package['manifest_path']).parent
        files = [f for f in sorted(folder.rglob('*')) if f.is_file()
                 and re.match(r'(licen[cs]e|copying|copyright|notice|unlicense)', f.name, re.I)
                 and f.suffix.lower() not in ('.rs', '.c', '.h')]
        if not files and package['repository'] in LICENSES:
            files = [LICENSES[package['repository']]]
        if not files:
            sys.exit(f'{package["name"]} has no license file: add its notice by hand')
        for f in files:
            text = f.read_text(encoding='utf-8', errors='replace').replace('\r\n', '\n').strip()
            name = f'{package["name"]} {package["version"]} ({package["license"]})'
            texts.setdefault(text, []).append(name)
    with open(to / 'THIRD-PARTY-NOTICES.txt', 'w', encoding='utf-8', newline='\n') as out:
        out.write('GTOpen is under the Apache License 2.0 (LICENSE.txt). Its programs contain the\n'
                  'open-source software below, each under its own license, and the Rust standard\n'
                  'library (MIT or Apache-2.0, https://www.rust-lang.org/policies/licenses).\n')
        for text, users in texts.items():
            out.write('\n' + '=' * 78 + '\n' + '\n'.join(dict.fromkeys(users)) + '\n'
                      + '-' * 78 + '\n' + text + '\n')
    shutil.copyfile(ROOT / 'LICENSE', to / 'LICENSE.txt')
    # The standard library's own list comes with the official toolchain.
    std = Path(output('rustc', '--print', 'sysroot').strip()) / 'share/doc/rust/COPYRIGHT-library.html'
    if std.is_file():
        shutil.copyfile(std, to / 'RUST-LIBRARY-NOTICES.html')
    elif os.environ.get('CI'):
        sys.exit(f'{std} is missing: a package that is given out needs it')
    else:
        print(f'note: no {std}; fine for a test, not for a package that is given out')


def check(folder):
    """No private file and no path of the building computer in the package."""
    marks = [str(path).encode() for path, _ in private_paths()]
    marks += [str(path).replace('\\', '/').encode() for path, _ in private_paths()]
    for f in folder.rglob('*'):
        parts = [p.lower() for p in f.relative_to(folder).parts]
        if any(p in NEVER for p in parts):
            sys.exit(f'{f} must not be in a package')
        if f.is_file():
            data = f.read_bytes()
            for mark in marks:
                if mark in data:
                    words = f'{f} names a folder of this computer: {mark.decode()}'
                    # The folders of GitHub's machines say nothing about anybody.
                    if not os.environ.get('CI'):
                        sys.exit(words)
                    print('note:', words)


def ico_images():
    """The pictures of tools/gtopen.ico by size (they are PNGs)."""
    data = (ROOT / 'tools/gtopen.ico').read_bytes()
    out = {}
    for i in range(struct.unpack('<H', data[4:6])[0]):
        width, _, _, _, _, _, size, at = struct.unpack('<BBBBHHII', data[6 + 16 * i:22 + 16 * i])
        out[width or 256] = data[at:at + size]
    return out


def mac(number, args):
    # Flops and turns solve on the Mac's own GPU (docs/metal.md).
    card = ('--features', 'server/metal')
    server = cargo_build('server', MAC_TARGET, 'apple-m1', *card) / 'gto-server'
    launcher = cargo_build('launcher', MAC_TARGET, 'apple-m1') / 'GTOpen'
    stage = OUT / 'macos'
    shutil.rmtree(stage, ignore_errors=True)
    app = stage / 'GTOpen.app'
    programs, resources = app / 'Contents/MacOS', app / 'Contents/Resources'
    programs.mkdir(parents=True)
    resources.mkdir()
    shutil.copy2(launcher, programs / 'GTOpen')
    shutil.copy2(server, programs / 'gto-server')
    copy_assets(resources / 'app')
    notices(MAC_TARGET, resources, *card)
    icons = BUILD / 'gtopen.iconset'
    shutil.rmtree(icons, ignore_errors=True)
    icons.mkdir(parents=True)
    pictures = ico_images()
    for name, size in [('16x16', 16), ('16x16@2x', 32), ('32x32', 32), ('32x32@2x', 64),
                       ('128x128', 128), ('128x128@2x', 256), ('256x256', 256)]:
        (icons / f'icon_{name}.png').write_bytes(pictures[size])
    run('iconutil', '-c', 'icns', icons, '-o', resources / 'gtopen.icns')
    with open(app / 'Contents/Info.plist', 'wb') as f:
        plistlib.dump({
            'CFBundleName': 'GTOpen',
            'CFBundleDisplayName': 'GTOpen',
            'CFBundleIdentifier': 'io.github.matthewpdingle.gtopen',
            'CFBundleExecutable': 'GTOpen',
            'CFBundleIconFile': 'gtopen',
            'CFBundlePackageType': 'APPL',
            'CFBundleInfoDictionaryVersion': '6.0',
            'CFBundleShortVersionString': number,
            'CFBundleVersion': number,
            'LSMinimumSystemVersion': MAC_MINIMUM,
            'LSApplicationCategoryType': 'public.app-category.games',
            'NSHighResolutionCapable': True,
        }, f)
    check(app)
    # "-" is an ad-hoc signature: no certificate and no secret. Apple silicon
    # starts no program without one, and an app whose files are not sealed is
    # called damaged instead of unverified.
    run('codesign', '--force', '--sign', '-', programs / 'gto-server')
    run('codesign', '--force', '--sign', '-', app)
    run('codesign', '--verify', '--deep', '--strict', app)
    (stage / 'Applications').symlink_to('/Applications')
    dmg = OUT / f'GTOpen-{number}-macos-apple-silicon.dmg'
    for attempt in range(3):
        dmg.unlink(missing_ok=True)
        try:
            run('hdiutil', 'create', '-volname', 'GTOpen', '-srcfolder', stage, '-fs', 'HFS+',
                '-format', 'UDZO', dmg)
            break
        except subprocess.CalledProcessError:
            # "Resource busy" while the system indexes the new volume
            if attempt == 2:
                raise
            time.sleep(5)
    return dmg


def windows(number, args):
    stage = OUT / 'windows'
    shutil.rmtree(stage, ignore_errors=True)
    stage.mkdir(parents=True)
    # Processors with AVX2 get the faster program; the launcher picks.
    card = ('--features', 'server/gpu,server/rocm')
    fast = cargo_build('server', WIN_TARGET, 'x86-64-v3', *card)
    shutil.copy2(fast / 'gto-server.exe', stage / 'gto-server.exe')
    any_pc = cargo_build('server', WIN_TARGET, 'x86-64', *card)
    shutil.copy2(any_pc / 'gto-server.exe', stage / 'gto-server-older-pc.exe')
    launcher = cargo_build('launcher', WIN_TARGET, 'x86-64')
    shutil.copy2(launcher / 'GTOpen.exe', stage / 'GTOpen.exe')
    shutil.copy2(ROOT / 'tools/gtopen.ico', stage / 'gtopen.ico')
    copy_assets(stage / 'app')
    card_programs(stage / 'gto-server-older-pc.exe', stage / 'app/cache/card-programs')
    notices(WIN_TARGET, stage, *card)
    check(stage)
    if args.no_setup:
        return stage
    compiler = shutil.which('ISCC') or next(
        (p for p in [Path(os.environ.get(v, 'C:\\'), 'Inno Setup 6', 'ISCC.exe')
                     for v in ('ProgramFiles(x86)', 'ProgramFiles')] if p.is_file()), None)
    if not compiler:
        sys.exit('Inno Setup 6 (ISCC.exe) was not found')
    name = f'GTOpen-{number}-windows-setup'
    run(compiler, '/Qp', f'/DVersion={number}', f'/DStage={stage}', f'/DOut={OUT}',
        f'/DName={name}', ROOT / 'tools/package/windows.iss')
    return OUT / f'{name}.exe'


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--tag', help='stop unless this release tag (v1.2.3) is the version')
    parser.add_argument('--no-setup', action='store_true',
                        help='Windows: stop at the folder, without Inno Setup')
    args = parser.parse_args()
    number = version()
    if args.tag and args.tag != f'v{number}':
        sys.exit(f'the tag is {args.tag}, but the newest entry of CHANGELOG.md is {number}')
    OUT.mkdir(parents=True, exist_ok=True)
    if sys.platform == 'darwin' and platform.machine() == 'arm64':
        made = mac(number, args)
    elif sys.platform == 'win32':
        made = windows(number, args)
    else:
        sys.exit('packages are built on an Apple silicon Mac or on Windows')
    print(made)


if __name__ == '__main__':
    main()
