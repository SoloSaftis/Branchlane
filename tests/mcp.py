"""End-to-end stdio checks using an isolated config directory and fictional files."""
import json, os, subprocess as sp, sys, tempfile, time
from pathlib import Path

tmp = tempfile.TemporaryDirectory()
root = Path(tmp.name)
env = dict(os.environ, XDG_CONFIG_HOME=str(root / "config"), GIT_CONFIG_NOSYSTEM="1",
           GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file",
           GIT_AUTHOR_NAME="Sol", GIT_AUTHOR_EMAIL="sol@example.org",
           GIT_COMMITTER_NAME="Sol", GIT_COMMITTER_EMAIL="sol@example.org")
app = sp.Popen([sys.argv[1], sys.argv[2] if len(sys.argv)>2 else "--mcp"],
               env=env, text=True, stdin=sp.PIPE, stdout=sp.PIPE)
seen = set()
serial = 0

def rpc(method, **params):
    global serial
    serial += 1
    request = dict(jsonrpc="2.0", method=method, params=params)
    if not method.startswith("notifications/"):
        request["id"] = serial
    print(json.dumps(request), file=app.stdin, flush=True)
    if "id" in request:
        result = json.loads(app.stdout.readline())
        assert result["id"] == serial and "result" in result, result
        return result["result"]

def call(name, fail=False, **args):
    r = rpc("tools/call", name=name, arguments=args)
    assert r["isError"] == fail, (name, args, r)
    if not fail:
        if name == "app_command":
            seen.add(args["command"])
        return json.loads(r["content"][0]["text"])

def cmd(command, **args):
    return call("app_command", command=command, **args)

info = rpc("initialize", protocolVersion="2025-06-18", capabilities={}, clientInfo=dict(name="check",version="1"))
assert info["protocolVersion"] == "2025-06-18"
rpc("notifications/initialized")
assert rpc("ping") == {}
tools = rpc("tools/list")["tools"]
assert len({t["name"] for t in tools}) == len(tools)
assert call("get_state")["version"] == info["serverInfo"]["version"]
catalog = {row["command"] for row in call("list_commands")}
assert catalog == set(next(t for t in tools if t["name"]=="app_command")["inputSchema"]["properties"]["command"]["enum"])
call("app_command", command="invalid", fail=True)
call("get_state", unknown=True, fail=True)
for page in ("User Guide","Keyboard Shortcuts","MCP Server",next(n for n in catalog if n.startswith("About "))):
    assert cmd(page)["help"] == page
    call("dismiss")
call("set_setting",key="scale",value="105")
assert call("list_settings")["scale"] == 105
repo=root/"Moonfall"
repo.mkdir()
def git(*args,cwd=repo):
    return sp.check_output(["git",*args],text=True,cwd=cwd,env=env).strip()

cmd("Settings")
call("dismiss")
call("set_setting",key="history_width",value="450")
cmd("Reset layout")
cmd("Create repository",path=str(repo),confirm=True)
cmd("Open repository",path=str(repo))
spell = repo/"spells.txt"
spell.write_text("snow\n")
call("open_repository",path=str(repo))
cmd("Refresh")
assert "snow" in call("diff",path=spell.name)["patch"]
cmd("Changes")
assert "snow" in cmd("Preview file",path=spell.name)["patch"]
cmd("Stage",path=spell.name,fail=True)
assert not git("diff","--cached","--name-only")
cmd("Stage",path=spell.name,confirm=True)
cmd("Unstage",path=spell.name,confirm=True)
cmd("Stage all",confirm=True)
cmd("Commit",message="Snow",confirm=True)
base=git("branch","--show-current")
spell.write_text("snow\nstorm\nicicle\n")
call("stage",path=spell.name,hunk=0,lines="1",confirm=True)
assert git("show",":spells.txt")=="snow\nstorm"
call("stage",path=spell.name,hunk=0,lines="1",unstage=True,confirm=True)
assert not git("diff","--cached","--name-only")
spell.write_text("storm\n")
cmd("Stage hunk",path=spell.name,hunk=0,confirm=True)
assert git("diff","--cached","--name-only")==spell.name
cmd("Unstage hunk",path=spell.name,hunk=0,confirm=True)
cmd("Stage all",confirm=True)
cmd("Unstage all",confirm=True)
cmd("Stash",confirm=True)
assert spell.read_text()=="snow\n"
cmd("Apply stash",confirm=True)
assert spell.read_text()=="storm\n"
cmd("Create branch",branch="dragons",confirm=True)
call("stage",path=spell.name,confirm=True)
call("commit",message="Storm",confirm=True)
storm=git("rev-parse","HEAD")
assert call("history")[0]["id"] == storm
assert "Storm" in call("show_commit",id=storm)["patch"]
cmd("Switch branch",branch=base,confirm=True)
spell.write_text("ice\n")
cmd("Stage all",confirm=True)
cmd("Commit",message="Ice",confirm=True)
cmd("Merge into current branch",branch="dragons",confirm=True,fail=True)
assert call("get_state")["merging"]
review=call("resolve_conflict",path=spell.name)
assert review["blocks"][0]["ours"]=="ice\n"
call("resolve_conflict",path=spell.name,original="stale",resolutions='["ice"]',confirm=True,fail=True)
cmd("Use ours",path=spell.name,confirm=True)
assert spell.read_text()=="ice\n"
cmd("Use theirs",path=spell.name,confirm=True)
assert spell.read_text()=="storm\n"
cmd("Stage",path=spell.name,confirm=True)
cmd("Commit",message="Merge skies",confirm=True)
assert len(git("rev-list","--parents","-1","HEAD").split())==3
cmd("Merge into current branch",branch="dragons",confirm=True)
cmd("All commits")
cmd("Load more")
assert cmd("Search",query="author:Sol path:spells.txt content:storm")
assert not cmd("Search",query="path:absent")
assert cmd("Search",query="storm")[0]["id"]==storm
cmd("Filter history",reference="refs/heads/dragons")
assert "Storm" in cmd("Show commit",id=storm)["patch"]
assert cmd("Copy ID")["id"]==storm
cmd("All commits")
cmd("Revert",id=storm,confirm=True)
cmd("Cherry-pick",id=storm,confirm=True)
remote=root/"castle.git"
git("clone","-q","--bare",".",str(remote))
dest=root/"forest"
dest.mkdir()
cmd("Clone repository",path=str(dest),url=str(remote),confirm=True)
cmd("Fetch",confirm=True)
cmd("Pull",confirm=True)
cmd("Push",confirm=True)
assert not git("status","--porcelain",cwd=dest)
assert not catalog-seen, catalog-seen
app.stdin.close()
assert app.wait(timeout=10)==0
print(info["serverInfo"],len(tools),"tools,",len(seen),"commands,",serial,"messages passed")
