#!/usr/bin/env python3
"""Private package dashboard: crates.io downloads, GitHub traffic, release assets.

Usage: python3 scripts/stats.py [--json]

Reads the public crates.io API; GitHub traffic endpoints need `gh auth` (they are
private to repo admins by design). Nothing here is deployed anywhere.
"""
import json
import subprocess
import sys
import urllib.request

CRATE = "openbrowse"
REPO = "vortex-303/openbrowse"


def get_json(url):
    req = urllib.request.Request(url, headers={"User-Agent": "openbrowse-stats"})
    with urllib.request.urlopen(req, timeout=20) as response:
        return json.loads(response.read())


def gh_json(path):
    result = subprocess.run(
        ["gh", "api", f"repos/{REPO}/{path}"], capture_output=True, text=True, timeout=30
    )
    if result.returncode != 0:
        return None
    return json.loads(result.stdout)


def main():
    as_json = "--json" in sys.argv
    crate = get_json(f"https://crates.io/api/v1/crates/{CRATE}")
    views = gh_json("traffic/views")
    clones = gh_json("traffic/clones")
    releases = gh_json("releases") or []

    data = {
        "crate": {
            "version": crate.get("max_stable_version") or crate.get("max_version") or "?",
            "downloads_total": crate.get("downloads") or 0,
            "downloads_recent_90d": crate.get("recent_downloads") or 0,
            "versions": [
                {"v": v["num"], "downloads": v["downloads"]} for v in crate.get("versions", [])
            ],
            "keywords": crate.get("keywords", []),
            "published_by": (crate.get("owner_user") or {}).get("login"),
        },
        "github": {
            "stargazers": None,
            "views_14d": (views or {}).get("count"),
            "views_uniques_14d": (views or {}).get("uniques"),
            "clones_14d": (clones or {}).get("count"),
            "clones_uniques_14d": (clones or {}).get("uniques"),
        },
        "releases": [
            {
                "tag": r.get("tag_name"),
                "assets": [
                    {"name": a["name"], "downloads": a.get("download_count", 0)}
                    for a in r.get("assets", [])
                ],
            }
            for r in releases[:5]
        ],
    }
    repo_info = gh_json("")
    if repo_info:
        data["github"]["stargazers"] = repo_info.get("stargazers_count")
        data["github"]["forks"] = repo_info.get("forks_count")

    if as_json:
        print(json.dumps(data, indent=2))
        return

    c, g = data["crate"], data["github"]
    print(f"# OpenBrowse package dashboard  ({c['version']})")
    print()
    print(f"crates.io   downloads {c['downloads_total']} total / {c['downloads_recent_90d']} last 90d"
          + ("" if c["keywords"] else "   (keywords not published yet — ships with next version)"))
    for v in c["versions"]:
        print(f"            {v['v']}: {v['downloads']}")
    print(f"            keywords: {', '.join(c['keywords']) or '(none)'}")
    print(f"github      stars {g['stargazers']}, forks {g.get('forks')}")
    print(f"            views 14d {g['views_14d']} ({g['views_uniques_14d']} unique)")
    print(f"            clones 14d {g['clones_14d']} ({g['clones_uniques_14d']} unique)")
    for r in data["releases"]:
        total = sum(a["downloads"] for a in r["assets"])
        print(f"release {r['tag']}: {total} asset downloads")
        for a in r["assets"]:
            print(f"            {a['name']}: {a['downloads']}")


if __name__ == "__main__":
    main()
