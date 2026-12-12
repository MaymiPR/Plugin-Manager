"""Write the release notes for a version: its section of CHANGELOG.md, verbatim, followed by the fixed footer
(what the release holds and where the install steps are). release.yml runs it; by hand:

    python scripts/release_notes.py 1.2.0 --out notes.md
    python scripts/release_notes.py 1.2.0-rc.1 --out notes.md        # a candidate: the "## Unreleased" section
    python scripts/release_notes.py 1.2.0 --no-footer                # the section alone, to stdout

Standard library only.
"""
import argparse, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'scripts'))
from bump_version import RELEASE_FOOTER  # noqa: E402


def section(changelog, version):
    """The text under `## <version>` (any "(date)" suffix) up to the next `## `; a pre-release reads Unreleased."""
    lines = changelog.replace('\r\n', '\n').split('\n')
    heads = [i for i, l in enumerate(lines) if l.startswith('## ')]
    want = 'Unreleased' if '-' in version else version
    for n, i in enumerate(heads):
        title = lines[i][3:].strip()
        if title == want or title.startswith(want + ' ('):
            end = heads[n + 1] if n + 1 < len(heads) else len(lines)
            return '\n'.join(lines[i + 1:end]).strip('\n')
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('version')
    ap.add_argument('--out')
    ap.add_argument('--no-footer', action='store_true')
    args = ap.parse_args()
    with open(os.path.join(ROOT, 'CHANGELOG.md'), encoding='utf-8') as fh:
        body = section(fh.read(), args.version)
    if body is None:
        sys.exit(f'CHANGELOG.md has no section for {args.version}')
    if not args.no_footer:
        body += '\n\n---\n\n' + RELEASE_FOOTER.format(version=args.version).strip() + '\n'
    if args.out:
        with open(args.out, 'w', encoding='utf-8', newline='\n') as fh:
            fh.write(body + '\n')
    else:
        print(body)
    return 0


if __name__ == '__main__':
    sys.exit(main())
