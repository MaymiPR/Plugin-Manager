"""Repository checks: every tracked text file against the hygiene and documentation rules (CONTRIBUTING.md).

    python scripts/check_repo.py              # every rule below; exit 1 on any finding
    python scripts/check_repo.py --release    # also the release rules
    python scripts/check_repo.py --fix        # rewrite the W findings (trailing whitespace, stray CRLF), then check

Each finding prints as `path:line: rule: text`. The files are the ones `git ls-files` lists; a file with a null byte
in its first 8 KB is binary and skipped. Rules:

    P  an absolute or machine path: a drive letter, a colon, a slash and Users; /Users/ or /home/ and a name
       (macOS's own /Users/Shared and the tests' placeholder home /Users/me pass)
    A  a network address of a real machine: an IPv4 address outside the ones a document may name (loopback, the
       unspecified address, the documentation ranges of RFC 5737; a line that names a software version is not read
       for addresses), a tailnet
       name (*.ts.net) or a private-use host name other than the example ones
    S  a secret: a value after a key that names a token, password, secret or key in an env, YAML, JSON or QML
       file, unless the value is empty or a placeholder (CHANGE_ME, <...>, an example word)
    Q  an attribution or quotation form: a co-author or session trailer, a request credited to a person, a
       transcript line that starts with User and a colon
    E  an e-mail address other than a users.noreply.github.com address
    D  an em or en dash in any text file; Markdown only: a heading that is a date or names a round, session, log,
       diary or progress, and a line that starts with an ISO date and a colon
    W  trailing whitespace; CRLF line endings
    V  the versions disagree: every file bump_version.py writes holds the same version

Licence texts (LICENSE, COPYING, THIRD-PARTY-NOTICES), CODE_OF_CONDUCT.md and the anonymized pages in
crates/pm-core/tests/fixtures/ are verbatim third-party text: the P, Q, E and D rules skip them. --release also requires `## Unreleased` as the first section of CHANGELOG.md, and
real images: docs/screenshots/hero.png, docs/branding/<id>-icon.png and docs/branding/<id>-social.png exist.
Standard library only.
"""
import argparse, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'scripts'))
from bump_version import PROJECT_ID, read_versions  # noqa: E402

VERBATIM = re.compile(r'(^|/)(LICENSE|COPYING|THIRD-PARTY-NOTICES[^/]*|CODE_OF_CONDUCT\.md|package-lock\.json)$|^crates/pm-core/tests/fixtures/')
GENERATED = re.compile(r'(^|/)(package-lock\.json|Cargo\.lock)$')
P_RULE = re.compile(r'[A-Za-z]:[\\/]Users\b|/Users/(?!Shared\b|me\b)[A-Za-z]|/home/[A-Za-z]')
IPV4 = re.compile(r'(?<![\d.])(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})(?![\d.])')
OK_IP = re.compile(r'^(127\.0\.0\.\d+|0\.0\.0\.0|192\.0\.2\.\d+|198\.51\.100\.\d+|203\.0\.113\.\d+|255\.255\.\d+\.\d+)$')
SOFTWARE = re.compile(r'(?i)software|firmware|version')
HOSTS = re.compile(r'\b[\w-]+(?:\.[\w-]+)*\.ts\.net\b|\b[\w-]+\.(?:lan|home|internal)\b', re.I)
SECRET_KEY = re.compile(r'''(?ix) \b([\w.-]*(?:token|password|passwd|secret|api_?key|passphrase)[\w.-]*) \s*[:=]\s* ["']?([^\s"',#}]+)''')
PLACEHOLDER = re.compile(r'(?i)^(change[_-]?me.*|paste-.*|<.*>|\$\{?.*|example.*|your[_-].*|x{3,}|\.{3}|…|true|false|null|none|""|\'\'|\{\{.*)$')
SECRET_FILES = re.compile(r'(\.env|env\.example|\.ya?ml|\.json|\.toml|\.conf)$')
Q_RULE = re.compile(r'(?i)^\s*(co-authored-by|claude-session|signed-off-by)\s*:|^User:\s|\bthe (owner|user) (asked|said|wants|told)\b')
EMAIL = re.compile(r'[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[A-Za-z]{2,}\b')
OK_EMAIL = re.compile(r'(?i)@\d+x\.(png|jpe?g)$|@users\.noreply\.github\.com$|@example\.(com|org|net)$|^git@github\.com$')
DASH = re.compile('[–—]')
D_HEAD = re.compile(r'(?i)^#+\s*(\d{4}-\d{2}-\d{2}\b|.*\b(session|round \d|diary|progress|worklog|log of)\b)')
D_LINE = re.compile(r'^\d{4}-\d{2}-\d{2}\s*:')


def tracked():
    out = subprocess.run(['git', '-C', ROOT, 'ls-files', '-z', '--cached', '--others', '--exclude-standard'],
                         capture_output=True, check=True).stdout.decode()
    return sorted(p for p in out.split('\0') if p and os.path.isfile(os.path.join(ROOT, p)))


def check_file(path, fix, findings):
    full = os.path.join(ROOT, path)
    with open(full, 'rb') as fh:
        raw = fh.read()
    if b'\0' in raw[:8192]:
        return
    text = raw.decode('utf-8', errors='replace')
    if GENERATED.search(path):
        return
    if fix and ('\r\n' in text or re.search(r'[ \t]+$', text, re.M)):
        text = re.sub(r'[ \t]+$', '', text.replace('\r\n', '\n'), flags=re.M)
        with open(full, 'w', encoding='utf-8', newline='\n') as fh:
            fh.write(text)
    verbatim = bool(VERBATIM.search(path))
    markdown = path.lower().endswith('.md')
    me = path == 'scripts/check_repo.py'

    def add(n, rule, what):
        findings.append(f'{path}:{n}: {rule}: {what.strip()[:120]}')

    for n, line in enumerate(text.split('\n'), start=1):
        if line.endswith('\r'):
            add(n, 'W', 'CRLF line ending')
        elif line != line.rstrip():
            add(n, 'W', 'trailing whitespace')
        if verbatim or me:
            continue
        if P_RULE.search(line):
            add(n, 'P', line)
        for m in IPV4.finditer(line):
            if SOFTWARE.search(line):
                continue                # a version can have four numbers too
            if all(int(g) < 256 for g in m.groups()) and not OK_IP.match(m.group(0)):
                add(n, 'A', m.group(0))
        for m in HOSTS.finditer(line):
            if 'example' not in m.group(0).lower():
                add(n, 'A', m.group(0))
        if SECRET_FILES.search(path):
            m = SECRET_KEY.search(line)
            if m and not line.lstrip().startswith(('#', '//')) and not PLACEHOLDER.match(m.group(2)) and len(m.group(2)) >= 12:
                add(n, 'S', m.group(1) + ' has a value')
        if Q_RULE.search(line):
            add(n, 'Q', line)
        for m in EMAIL.finditer(line):
            if not OK_EMAIL.search(m.group(0)):
                add(n, 'E', m.group(0))
        if DASH.search(line):
            add(n, 'D', 'em or en dash: ' + line)
        if markdown and (D_HEAD.match(line) or D_LINE.match(line)):
            add(n, 'D', line)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--release', action='store_true')
    ap.add_argument('--fix', action='store_true')
    args = ap.parse_args()
    findings = []
    for path in tracked():
        check_file(path, args.fix, findings)
    versions = read_versions()
    if len(set(versions.values())) > 1:
        findings.append('versions: V: ' + ', '.join(f'{k} {v}' for k, v in versions.items()))
    if args.release:
        log = open(os.path.join(ROOT, 'CHANGELOG.md'), encoding='utf-8').read()
        heads = [l for l in log.split('\n') if l.startswith('## ')]
        if not heads or heads[0].strip() != '## Unreleased':
            findings.append('CHANGELOG.md: release: the first section is not "## Unreleased"')
        for image in ('docs/screenshots/hero.png', f'docs/branding/{PROJECT_ID}-icon.png', f'docs/branding/{PROJECT_ID}-social.png'):
            if not os.path.isfile(os.path.join(ROOT, image)):
                findings.append(f'{image}: release: missing')
    for f in findings:
        print(f)
    print(f'check_repo: {len(findings)} finding(s)')
    return 1 if findings else 0


if __name__ == '__main__':
    sys.exit(main())
