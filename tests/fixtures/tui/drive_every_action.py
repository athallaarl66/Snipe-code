import datetime, os, shutil, sys, threading, time
from winpty import PtyProcess

binary, root = sys.argv[1:]
ROWS, COLS = 50, 180


class Screen:
    """Just enough VT emulation to read what ratatui drew through ConPTY."""

    def __init__(self):
        self.clear()
        self.pending = ''

    def clear(self):
        self.cells = [[' '] * COLS for _ in range(ROWS)]
        self.y = self.x = 0

    def text(self):
        return '\n'.join(''.join(row) for row in self.cells)

    def feed(self, data):
        data = self.pending + data
        self.pending = ''
        i = 0
        while i < len(data):
            c = data[i]
            if c == '\x1b':
                if i + 1 >= len(data):
                    break
                kind = data[i + 1]
                if kind == '[':
                    j = i + 2
                    while j < len(data) and not '@' <= data[j] <= '~':
                        j += 1
                    if j >= len(data):
                        break
                    self.csi(data[i + 2:j], data[j])
                    i = j + 1
                elif kind == ']':
                    j = data.find('\x07', i)
                    if j < 0:
                        break
                    i = j + 1
                else:
                    i += 2
                continue
            if c == '\r':
                self.x = 0
            elif c == '\n':
                self.down()
            elif c == '\b':
                self.x = max(self.x - 1, 0)
            elif c >= ' ':
                if self.x >= COLS:
                    self.x = 0
                    self.down()
                self.cells[self.y][self.x] = c
                self.x += 1
            i += 1
        self.pending = data[i:]

    def down(self):
        if self.y == ROWS - 1:
            self.cells.pop(0)
            self.cells.append([' '] * COLS)
        else:
            self.y += 1

    def csi(self, args, op):
        if args.startswith('?'):
            if args == '?1049' and op in 'hl':
                self.clear()
            return
        nums = [int(n) if n.isdigit() else 0 for n in args.split(';')]
        n = max(nums[0], 1)
        if op in 'Hf':
            self.y = min(n, ROWS) - 1
            self.x = min(max(nums[1] if len(nums) > 1 else 1, 1), COLS) - 1
        elif op == 'J' and nums[0] in (2, 3):
            keep = (self.y, self.x)
            self.clear()
            self.y, self.x = keep
        elif op == 'K':
            self.cells[self.y][self.x:] = [' '] * (COLS - self.x)
        elif op == 'X':
            end = min(self.x + n, COLS)
            self.cells[self.y][self.x:end] = [' '] * (end - self.x)
        elif op == 'C':
            self.x = min(self.x + n, COLS - 1)
        elif op == 'D':
            self.x = max(self.x - n, 0)
        elif op == 'A':
            self.y = max(self.y - n, 0)
        elif op == 'B':
            self.y = min(self.y + n, ROWS - 1)
        elif op == 'G':
            self.x = min(n, COLS) - 1
        elif op == 'd':
            self.y = min(n, ROWS) - 1


project = os.path.join(root, 'proj')
os.makedirs(project)
os.makedirs(os.path.join(root, 'out'))
with open(os.path.join(project, 'app.js'), 'w') as f:
    f.write('const token = "k9f2c1a7";\n')
with open(os.path.join(root, 'q.json'), 'w') as f:
    f.write('{"version":1,"enabled":true,"metrics":[{"id":"source-line-length","version":1,"unit":"characters",'
            '"required":true,"comparison":"maximum","threshold":200,"unknown":"unknown","exclusions":[]}]}')
scenario = '"objective":"o","precondition":"p","input":"i","expected_result":"e"'
with open(os.path.join(project, 'req.json'), 'w') as f:
    f.write('{"version":1,"requirements":[{"id":"R1","scenarios":[{"id":"a","category":"positive",%s},'
            '{"id":"b","category":"negative",%s}]}]}' % (scenario, scenario))

env = os.environ.copy()
for key in ('HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA'):
    env[key] = os.path.join(root, 'home')
env['SNIPE_CODE_DATA_DIR'] = os.path.join(root, 'data')
env['SNIPE_CODE_TEMPLATES'] = os.path.join(root, 'no-templates')

screen = Screen()
lock = threading.Lock()
proc = PtyProcess.spawn([binary], cwd=root, env=env, dimensions=(ROWS, COLS))


def reader():
    try:
        while True:
            data = proc.read(65536)
            with lock:
                screen.feed(data)
    except EOFError:
        pass


threading.Thread(target=reader, daemon=True).start()


def expect(*wanted):
    deadline = time.monotonic() + 20
    while True:
        with lock:
            text = screen.text()
        if all(w in text for w in wanted):
            return
        if time.monotonic() > deadline:
            raise AssertionError('missing %r on screen:\n%s' % (wanted, text))
        time.sleep(0.05)


def send(keys, times=1):
    for _ in range(times):
        proc.write(keys)
        time.sleep(0.12)


UP, DOWN, RIGHT, ENTER, ESC, CLEAR = '\x1b[A', '\x1b[B', '\x1b[C', '\r', '\x1b', '\x15'
current = 0


def open_action(index, title):
    global current
    send(ESC)
    expect('Up/Down choose')
    send(DOWN if index > current else UP, abs(index - current))
    current = index
    expect('> Actions', title)
    send(ENTER)


def done(code, command):
    expect('Exit code %s: snipe-code %s' % (code, command))


def back_from_terminal():
    expect('Press Enter to return')
    send(ENTER)


until = (datetime.date.today() + datetime.timedelta(days=30)).isoformat()
try:
    expect('SNIPE-CODE', 'Choose an action')

    open_action(1, 'Analyze')
    send(CLEAR)
    send('proj')
    send(ENTER)
    done(0, 'analyze proj')

    open_action(2, 'Inventory')
    send(ENTER)
    done(0, 'inventory proj --json')

    open_action(3, 'Scan')
    send(DOWN, 2)
    send(RIGHT)
    send(ENTER)
    done(0, 'scan proj --save --json')
    expect('Results 1/', 'HIGH')

    open_action(10, 'List saved scans')
    done(0, 'history list')
    expect('Results 1/1')
    send(ENTER)
    expect('Row values copied')

    open_action(11, 'Show a scan')
    send(ENTER)
    done(0, 'history show')

    open_action(12, 'Export scan JSON')
    send(DOWN)
    send('scan.json')
    send(ENTER)
    done(0, 'history export')

    open_action(15, 'Sync a saved scan')
    send(ENTER)
    done(0, 'issues sync')

    open_action(16, 'List issues')
    send(ENTER)
    done(0, 'issues list --project')
    expect('Results 1/')
    send(ENTER)
    expect('Row values copied')

    open_action(17, 'Overdue check')
    send(ENTER)
    done(0, 'issues notify')

    open_action(18, 'Assign owner')
    send(DOWN)
    send('team-a')
    send(ENTER)
    done(0, 'issues assign')

    open_action(19, 'Start work')
    send(ENTER)
    done(0, 'issues start')

    open_action(20, 'Record exception')
    send(DOWN)
    send(until)
    send(ENTER)
    done(0, 'issues exception')

    open_action(21, 'Mark false positive')
    send(DOWN)
    send(until)
    send(ENTER)
    done(0, 'issues false-positive')

    open_action(22, 'Decision history')
    send(ENTER)
    done(0, 'issues audit')

    open_action(4, 'Dashboard')
    # The exported file name is already filled in.
    expect('scan.json')
    send(DOWN)
    send('report.html')
    send(ENTER)
    done(0, 'dashboard scan.json --output report.html')
    assert os.path.isfile(os.path.join(root, 'report.html'))

    open_action(5, 'Export report')
    send(DOWN, 2)
    send('out')
    send(ENTER)
    done(0, 'export scan.json --format md --output out')
    assert os.path.isfile(os.path.join(root, 'out', 'Audit_Report.md'))

    open_action(8, 'Quality metrics gate')
    send(DOWN)
    send('q.json')
    send(ENTER)
    done(0, 'quality proj --config q.json')

    open_action(9, 'QA test plan')
    send(DOWN)
    send('proj/req.json')
    send(ENTER)
    done(0, 'qa plan proj --input proj/req.json')

    open_action(7, 'Verify')
    send(ENTER)
    back_from_terminal()
    done(3, 'verify proj')

    open_action(6, 'Legacy audit')
    send(DOWN)
    send('md')
    send(ENTER)
    back_from_terminal()
    done(1, 'audit proj --export md')

    open_action(0, 'New project wizard')
    send(RIGHT)
    send(ENTER)
    expect('[1/8]')
    send(ESC)
    back_from_terminal()
    done(0, 'new --dry-run')

    open_action(13, 'Delete project: preview')
    send(ENTER)
    done(0, 'history delete')
    expect('permanently delete 1 scan run')

    open_action(14, 'Delete project: confirm')
    send(ENTER)
    expect('Type DELETE to confirm.')
    send(DOWN, 2)
    send('DELETE')
    send(ENTER)
    expect('Deleted 1 scan run')

    open_action(23, 'Install AI skills')
    send(DOWN)
    send(RIGHT)
    send(ENTER)
    done(0, 'skill claude --install')
    assert os.path.isfile(os.path.join(root, 'home', '.claude', 'skills', 'snipe-code-audit', 'SKILL.md'))

    open_action(24, 'Help')
    send(ENTER)
    done(0, 'help')

    open_action(25, 'FAQ')
    done(0, 'faq')

    open_action(26, 'Version')
    done(0, 'version')

    send(ESC)
    send('?')
    expect('Where to start', 'Esc close')
    send(ESC)
    send('/')
    send('faq')
    expect('Search: faq', 'Common questions.')
    send(ESC)
    send('q')
    deadline = time.monotonic() + 10
    while proc.isalive() and time.monotonic() < deadline:
        time.sleep(0.05)
    assert not proc.isalive(), 'did not quit'
    assert proc.exitstatus == 0, proc.exitstatus
    print('every action passed')
finally:
    if proc.isalive():
        proc.terminate(force=True)
