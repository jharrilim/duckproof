"""Writes `sources.json`: which packages the gate checks, by the URL and SHA-256 PyPI gives for each.

Usage: pin.py   (run again only to change what is checked, which is the user's to decide)
"""
import json
import pathlib
import urllib.request

# Projects mistakes are planted in, from their source distributions, or a wheel that ships the tests.
PLANTED = {"toolz": ("toolz", "1.2.0", "whl"), "peewee": ("peewee", "4.5.4", "tar.gz"), "boltons": ("boltons", "26.2.0", "tar.gz")}
# Working code: what is newly said of it is wrong until read and found right.
CORPUS = """
attrs==26.1.0 babel==2.19.0 beautifulsoup4==4.15.0 boto3==1.45.7 botocore==1.45.7 celery==5.7.0 CherryPy==18.10.0
click==8.5.1 docutils==0.23.2 gunicorn==27.0.1 html5lib==1.1 httpx==0.29.0 invoke==3.0.3 jinja2==3.1.6 kombu==5.7.0
mako==1.4.3 markdown==3.11.4 marshmallow==4.4.0 networkx==3.7 nltk==3.10.4 paramiko==5.1.0 pexpect==4.9.0
pip==26.3.1 pluggy==1.7.0 prompt_toolkit==3.0.53 pygments==2.21.1 pyramid==2.1 pytest==9.2.0 redis==8.2.1
requests==2.34.2 scrapy==2.20.0 setuptools==84.2.1 simplejson==4.3.0 sphinx==9.2.0 sqlalchemy==2.1.10
sympy==1.14.0 tornado==6.6.2 tqdm==4.70.2 urllib3==2.8.1 webob==1.8.11 werkzeug==3.1.9
bottle==0.12.25 flask==3.1.3 rich==15.0.0 ansible==1.9.6
""".split()


def pin(name, version, kind):
    with urllib.request.urlopen(f"https://pypi.org/pypi/{name}/{version}/json") as answer:
        files = json.load(answer)["urls"]
    # Compiled code is not read: any wheel of a version has the same Python in it.
    wheels = [file for file in files if file["filename"].endswith(".whl")]
    plain = [file for file in wheels if "-none-any" in file["filename"]]
    linux = [file for file in wheels if "manylinux" in file["filename"] and "x86_64" in file["filename"]]
    archives = [file for file in files if file["filename"].endswith(".tar.gz")]
    found = (archives if kind == "tar.gz" else []) or plain or sorted(linux, key=lambda file: file["filename"]) or archives
    return {"name": name.lower(), "version": version, "url": found[0]["url"], "sha256": found[0]["digests"]["sha256"]}


sources = {
    "planted": {name: pin(*spec) for name, spec in PLANTED.items()},
    "corpus": [pin(*spec.split("=="), "whl") for spec in CORPUS],
}
pathlib.Path(__file__).with_name("sources.json").write_text(json.dumps(sources, indent=1) + "\n")
