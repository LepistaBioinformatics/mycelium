"""Parse hosted-login test values: sign-in codes from mail, form fields from pages.

Pure helpers shared by smoke runners.
"""
import argparse
import re
import sys
from html.parser import HTMLParser
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-9;]*m")
STUB_HEADER = re.compile(r"^\s*To:\s*(\S+)\s*\r?\n\s*Subject:\s*(.*?)\s*$", re.MULTILINE)
SUBJECT_CODE = re.compile(r":\s*([0-9]{6})$")


def extract_subject_code(subject: str) -> str:
    """The 6-digit sign-in code at the end of a hosted-login email subject."""
    if "bootstrap" in subject.lower():
        return ""
    match = SUBJECT_CODE.search(subject.strip())
    return match.group(1) if match else ""


def extract_login_code(text: str, recipient: str) -> str:
    """The last sign-in code sent to `recipient` in a stub transport log."""
    clean = ANSI.sub("", text)
    for to, subject in reversed(STUB_HEADER.findall(clean)):
        if to.lower() != recipient.lower():
            continue
        code = extract_subject_code(subject)
        if code:
            return code
    return ""


class _HiddenParser(HTMLParser):
    def __init__(self, name: str):
        super().__init__()
        self.name = name
        self.value = ""

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if tag == "input" and values.get("name") == self.name:
            self.value = values.get("value") or ""


def extract_input_value(page: str, name: str) -> str:
    """Value of the `<input name=...>` field of an HTML form."""
    parser = _HiddenParser(name)
    parser.feed(page)
    return parser.value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", nargs="?")
    parser.add_argument("--to", help="recipient whose sign-in code to read from a stub log")
    parser.add_argument("--offset", type=int, default=0, help="ignore the log bytes before this offset")
    parser.add_argument("--input", help="print the value of this form field of the page")
    args = parser.parse_args()
    if args.path:
        with Path(args.path).open("rb") as handle:
            handle.seek(args.offset)
            text = handle.read().decode("utf-8", errors="replace")
    else:
        text = sys.stdin.read()
    if args.input:
        print(extract_input_value(text, args.input))
        return
    if not args.to:
        parser.error("--to or --input is required")
    print(extract_login_code(text, args.to))


if __name__ == "__main__":
    main()
