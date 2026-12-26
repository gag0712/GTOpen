#!/usr/bin/env python3
"""Try an installed GTOpen the way a player would, away from the checkout.

    python3 tools/package/smoke.py /path/to/GTOpen.app
    python  tools\\package\\smoke.py C:\\path\\to\\the\\installed\\folder

It starts the app with an empty home folder on a spare port (never 3737),
solves a river, saves it, loads it, solves a small flop (and says on what) and
a small preflop game with the shipped nets, quits, moves the app while it runs (on
a Mac), and checks that nothing was written into the program's own folder. No
browser is opened.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))
RIVER = {
    'board': 'Ks7h2d5c9s', 'range_oop': 'AA,KK,A5s-A2s,KQs,87s', 'range_ip': 'QQ-88,AJs-A9s,KQs,KJs',
    'starting_pot': 20, 'effective_stack': 60,
    'oop': [{'bet': '75', 'raise': '60', 'donk': ''}] * 3,
    'ip': [{'bet': '75', 'raise': '60', 'donk': ''}] * 3,
}
FLOP = {**RIVER, 'board': 'Ks7h2d', 'range_oop': '22+,A2s+,K9s+,QTs+,ATo+', 'range_ip': '22+,A2s+,K9s+,QTs+,ATo+'}
PREFLOP = {
    'positions': ['BTN', 'SB', 'BB'], 'stack': 40.0, 'posts': [0, 0.5, 1.0], 'ante': 0.0, 'limp': False,
    'open_raises': [2.5], 'raise_mults': [3.0], 'max_raises': 3, 'add_allin': False,
    'rake_pct': 5.0, 'rake_cap': 3.0, 'no_flop_no_drop': True,
    'realization': 'leafnet', 'leaf_net': 'v4', 'leaf_net_3p': 'v1',
    'call_only_seats': [], 'open_raises_by_seat': None, 'raise_mults_by_seat': None,
}
TOURNAMENT = {**PREFLOP, 'rake_pct': 0.0, 'rake_cap': 0.0, 'leaf_net_3p': None, 'icm': {'payouts': [50.0, 30.0, 20.0]}, 'leaf_net_icm': 'v1'}


def contents(folder):
    return {str(p.relative_to(folder)): (p.stat().st_mtime_ns, hashlib.sha256(p.read_bytes()).hexdigest())
            for p in sorted(folder.rglob('*')) if p.is_file()}


class App:
    def __init__(self, program, home):
        self.launcher = program / ('Contents/MacOS/GTOpen' if sys.platform == 'darwin' else 'GTOpen.exe')
        self.home = home
        with socket.socket() as s:
            s.bind(('127.0.0.1', 0))
            self.port = s.getsockname()[1]
        assert self.port != 3737
        self.server = None

    def open(self):
        env = {k: v for k, v in os.environ.items() if not k.startswith(('GTOPEN_', 'SOLVER_', 'PREFLOP_'))}
        env.update(HOME=str(self.home), LOCALAPPDATA=str(self.home), PORT=str(self.port),
                   GTOPEN_NO_BROWSER='1', SOLVER_THREADS='2')
        # Output to files: on Windows the server must not keep a pipe open.
        with tempfile.TemporaryFile() as out:
            code = subprocess.run([self.launcher], env=env, cwd=self.home, stdout=out,
                                  stderr=subprocess.STDOUT, timeout=90).returncode
            out.seek(0)
            text = out.read().decode()
        started = re.search(r'^server (\d+)', text, re.M)
        if started:
            self.server = int(started[1])
        assert code == 0 and f'open http://127.0.0.1:{self.port}' in text, (code, text)
        return bool(started)

    def ask(self, path, body=None, status=200):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(f'http://127.0.0.1:{self.port}{path}', data=data,
                                         headers={'Content-Type': 'application/json'} if data else {})
        try:
            with OPENER.open(request, timeout=300) as reply:
                code, text = reply.status, reply.read()
        except urllib.error.HTTPError as e:
            code, text = e.code, e.read()
        assert code == status, (path, code, text[:500])
        try:
            return json.loads(text)
        except ValueError:
            return text.decode()

    def wait(self, path):
        until = time.time() + 300
        while time.time() < until:
            state = self.ask(path)
            if state['state'] not in ('running', 'idle', 'ready'):
                return state
            time.sleep(0.1)
        raise AssertionError(f'{path} did not finish')

    def gone(self, seconds=15):
        until = time.time() + seconds
        while time.time() < until:
            with socket.socket() as s:
                if s.connect_ex(('127.0.0.1', self.port)):
                    self.server = None
                    return True
            time.sleep(0.1)
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('program', type=Path)
    program = parser.parse_args().program.resolve()
    before = contents(program)
    with tempfile.TemporaryDirectory(prefix='GTOpen home ', ignore_cleanup_errors=True) as tmp:
        home = Path(tmp).resolve()
        data = home / ('Library/Application Support/GTOpen' if sys.platform == 'darwin' else 'GTOpen')
        app = App(program, home)
        try:
            assert app.open(), 'the first start starts a server'
            version = app.ask('/api/version')
            assert version['packaged'] is True and version['version'] and not version['replaced'], version
            print('running', version['version'])
            assert 'id="app-quit"' in app.ask('/')
            assert not app.open(), 'a second start only opens the page'
            assert not (data / 'logs/server-before.log').exists()

            nets = app.ask('/api/preflop/leafnets')
            there = {n['id'] for n in nets['nets'] if n['available']}
            assert {'v1', 'v2', 'v3', 'v4'} <= there, nets

            app.ask('/api/spot', RIVER)
            app.ask('/api/solve', {'target_exploit_pct': 0.3})
            solved = app.wait('/api/status')
            assert solved['state'] == 'done', solved
            app.ask('/api/save', {'name': 'smoke river'})
            app.ask('/api/spot', {**RIVER, 'board': 'Ks7h2d5c9d'})
            app.ask('/api/load', {'name': 'smoke river'})
            loaded = app.ask('/api/status')
            assert loaded['tree']['board'].startswith('Ks7h2d5c9s'), loaded['tree']
            print('river solved, saved and loaded:', loaded['iteration'], 'rounds')

            # on a Mac's own GPU, or an NVIDIA or AMD card where there is one
            app.ask('/api/spot', {**RIVER, 'board': 'Ks7h2d'})
            app.ask('/api/solve', {'target_exploit_pct': 1.0})
            solved = app.wait('/api/status')
            assert solved['state'] == 'done', solved
            print('flop solved on the', 'GPU' if solved['gpu'] else 'processor', solved['gpu_note'])

            app.ask('/api/preflop/spot', TOURNAMENT)
            app.ask('/api/preflop/spot', PREFLOP)
            app.ask('/api/preflop/solve', {'iterations': 60, 'target_gap': 0.0})
            assert app.wait('/api/preflop/status')['state'] == 'done'
            app.ask('/api/preflop/save', {'name': 'smoke lab'})
            app.ask('/api/preflop/load', {'name': 'smoke lab'})
            print('preflop game solved with the shipped nets, saved and loaded')

            app.ask('/api/spot', FLOP)
            app.ask('/api/solve', {'target_exploit_pct': 0.0001, 'max_iterations': 1000000})
            words = app.ask('/api/quit', {'force': False}, status=409)
            assert 'a postflop solve' in words, words
            assert app.ask('/api/status')['state'] == 'running', 'a refused quit leaves the solve alone'
            app.ask('/api/quit', {'force': True})
            assert app.gone(), 'QUIT ends the server'
            print('quit: refused during a solve, done when confirmed')

            assert app.open(), 'it starts again'
            assert any('smoke river' in json.dumps(s) for s in app.ask('/api/saves')), 'the save is still there'
            if sys.platform == 'darwin':
                # Windows does not let a running program's folder be moved
                elsewhere = program.rename(program.with_name('moved ' + program.name))
                try:
                    assert '/api/quit' in app.ask('/', status=404), 'a moved app can still be quit'
                    assert app.ask('/api/version')['replaced'], 'it knows that its files are not those it started with'
                finally:
                    elsewhere.rename(program)
            app.ask('/api/quit', {'force': False})
            assert app.gone()
        except BaseException:
            for log in sorted((data / 'logs').glob('*.log')):
                print(f'--- {log.name}\n{log.read_text(errors="replace")[-4000:]}')
            raise
        finally:
            if app.server:
                os.kill(app.server, signal.SIGTERM)
                time.sleep(1)
        assert contents(program) == before, 'something was written into the program folder'
        print('nothing was written into', program)
        print('written into the data folder:')
        for f in sorted(p for p in home.rglob('*') if p.is_file()):
            print('  ', f.relative_to(home), f.stat().st_size)
            assert data in f.parents, f'{f} is outside {data}'


if __name__ == '__main__':
    main()
