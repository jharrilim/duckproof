"""Fetches what the gate checks (`sources.json`) into a directory, each package in one of its own.

Usage: fetch.py DIR   (what is there already is left; nothing fetched is run)
DIR/planted/NAME and DIR/corpus/NAME, and DIR/corpus/stdlib, the standard library of this Python.
"""
import concurrent.futures
import hashlib
import io
import json
import pathlib
import shutil
import sys
import sysconfig
import tarfile
import urllib.request
import zipfile

SOURCES = pathlib.Path(__file__).with_name("sources.json")


def fetch(source, into):
    if into.exists():
        return
    with urllib.request.urlopen(source["url"]) as answer:
        data = answer.read()
    found = hashlib.sha256(data).hexdigest()
    if found != source["sha256"]:
        sys.exit(f"{source['url']}: its SHA-256 is {found}, not the one pinned")
    part = into.with_name(into.name + ".part")
    shutil.rmtree(part, ignore_errors=True)
    part.mkdir(parents=True)
    if source["url"].endswith(".whl"):
        zipfile.ZipFile(io.BytesIO(data)).extractall(part)
    else:
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            archive.extractall(part, filter="data")
        # The one directory a source distribution holds.
        [top] = part.iterdir()
        for held in list(top.iterdir()):
            held.rename(part / (held.name + ".moved" if held.name == top.name else held.name))
        top.rmdir()
        moved = part / (top.name + ".moved")
        if moved.exists():
            moved.rename(part / top.name)
    part.rename(into)


def stdlib(into):
    if into.exists():
        return
    skip = shutil.ignore_patterns("__pycache__", "site-packages", "dist-packages", "idle_test", "lib-dynload", "config-*", "test")
    shutil.copytree(sysconfig.get_paths()["stdlib"], into, ignore=skip)


def main(root):
    sources = json.loads(SOURCES.read_text())
    jobs = [(source, root / "planted" / name) for name, source in sources["planted"].items()]
    jobs += [(source, root / "corpus" / source["name"]) for source in sources["corpus"]]
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        for done in [pool.submit(fetch, *job) for job in jobs]:
            done.result()
    stdlib(root / "corpus" / "stdlib")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]).resolve())
