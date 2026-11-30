"""Read hosted-login sign-in codes from the private test Mailpit API.

  read_test_mail.py --latest-id        ID of the newest message ("" when none)
  read_test_mail.py EMAIL [SINCE_ID]   newest code sent to EMAIL after SINCE_ID
"""
import json
import os
import sys
from urllib.request import urlopen
from extract_login_code import extract_subject_code


def fetch(path):
    with urlopen(os.environ["PSIG_MAIL_API"] + path, timeout=5) as response:
        return json.load(response)


def latest_code(messages, email, since_id=""):
    # Mailpit lists the newest message first.
    for message in messages:
        if since_id and message["ID"] == since_id:
            break
        if not any(recipient["Address"].lower() == email.lower() for recipient in message["To"]):
            continue
        code = extract_subject_code(message["Subject"])
        if code:
            return code
    return ""


if __name__ == "__main__":
    messages = fetch("/api/v1/messages")["messages"]
    if sys.argv[1] == "--latest-id":
        print(messages[0]["ID"] if messages else "")
    else:
        print(latest_code(messages, sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""))
