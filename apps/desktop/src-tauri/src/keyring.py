"""Copies a sandbox's login keyring to a file and back. A sandbox's keyring is
made fresh at every boot (keyring.sh), so a key an agent keeps there, like
omp's credential key, reaches the next task machine only through this file.

  dump FILE   every item in the login keyring, secrets included, owner-only
  load FILE   puts each item back, over one with the same attributes
"""
import json
import os
import sys

import gi

gi.require_version("Secret", "1")
from gi.repository import Secret  # noqa: E402


def login():
    service = Secret.Service.get_sync(Secret.ServiceFlags.OPEN_SESSION, None)
    return Secret.Collection.for_alias_sync(service, "default", Secret.CollectionFlags.LOAD_ITEMS, None)


def dump(path):
    keyring = login()
    items = []
    if keyring is not None and not keyring.get_locked():
        for item in keyring.get_items():
            item.load_secret_sync(None)
            value = item.get_secret()
            text = value.get_text() if value is not None else None
            if text is None:
                continue
            items.append({
                "label": item.get_label(),
                "attributes": dict(item.get_attributes()),
                "type": value.get_content_type(),
                "secret": text,
            })
    os.makedirs(os.path.dirname(path), exist_ok=True)
    temp = path + ".tmp"
    with os.fdopen(os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
        json.dump(items, f)
    os.replace(temp, path)
    print(len(items))


def load(path):
    keyring = login()
    if keyring is None or keyring.get_locked():
        sys.exit("the login keyring isn't open")
    with open(path) as f:
        items = json.load(f)
    for item in items:
        value = Secret.Value.new(item["secret"], -1, item.get("type") or "text/plain")
        Secret.Item.create_sync(
            keyring, None, item["attributes"], item["label"], value, Secret.ItemCreateFlags.REPLACE, None
        )
    print(len(items))


if __name__ == "__main__":
    {"dump": dump, "load": load}[sys.argv[1]](sys.argv[2])
