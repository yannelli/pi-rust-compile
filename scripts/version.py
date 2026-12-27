"""Select a release from Conventional Commits. Update only the build checkout."""
import re
import subprocess
import sys
from pathlib import Path


def version(previous, messages):
    if not previous:
        return "0.1.0"
    major, minor, patch = map(int, previous.removeprefix("v").split("."))
    if re.search(r"(?m)^(?:[a-z]+(?:\([^)]+\))?!:|BREAKING[ -]CHANGE:)", messages):
        return f"{major + 1}.0.0"
    if re.search(r"(?m)^feat(?:\([^)]+\))?:", messages):
        return f"{major}.{minor + 1}.0"
    if re.search(r"(?m)^(fix|perf|revert)(?:\([^)]+\))?:", messages):
        return f"{major}.{minor}.{patch + 1}"
    return ""


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def apply(number):
    if not re.fullmatch(r"\d+\.\d+\.\d+", number):
        raise ValueError(number)
    for path, prefix in (("Cargo.toml", 'version = "'),
                         ("Cargo.lock", 'name = "pi-rust-compile"\nversion = "')):
        file = Path(path)
        text, count = re.subn(re.escape(prefix) + r'\d+\.\d+\.\d+"',
                              prefix + number + '"', file.read_text(), count=1)
        if count != 1:
            raise ValueError(path)
        file.write_text(text)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        apply(sys.argv[1])
    else:
        tags = git("tag", "--merged", "HEAD", "--sort=-v:refname", "--list", "v*").splitlines()
        latest = next((tag for tag in tags if re.fullmatch(r"v\d+\.\d+\.\d+", tag)), "")
        print(version(latest, git("log", "--format=%B", latest + "..HEAD" if latest else "HEAD")))
