"""Isolated Phase 2 runner. Requires PostgreSQL tools on PATH."""
import argparse
import base64
import hmac
import http.client
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager

from test_phase1 import port, process, await_port

PROJECT = "visualizer-import-pilot"
ROOT = f"/v1/projects/{PROJECT}"


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=")


def identity(env, actor, **overrides):
    now = int(time.time())
    claims = dict(iss="factorium-local", aud="factorium", sub=actor, iat=now,
                  exp=now+300, jti=secrets.token_hex(16), amr=["fixture-mfa"])
    claims.update(overrides)
    msg = b64(b'{"alg":"HS256","typ":"JWT"}') + b"." + b64(json.dumps(claims).encode())
    sig = hmac.digest(env["FACTORIUM_ISSUER_KEY"].encode(), msg, "sha256")
    return (msg+b"."+b64(sig)).decode()


def request(env, path, data=None, cookie="", expected=200, headers=None):
    conn = http.client.HTTPConnection("127.0.0.1", int(env["FACTORIUM_PORT"]), timeout=12)
    fields = {"Content-Type": "application/json", "Cookie": cookie, "X-Factorium": "local"}
    fields.update(headers or {})
    raw = json.dumps(data).encode() if data is not None else None
    conn.request("POST" if raw else "GET", path, raw, fields)
    resp = conn.getresponse()
    body = resp.read()
    conn.close()
    assert resp.status == expected, (path, expected, resp.status, body[:300])
    if path == "/v1/session" and expected == 200:
        value = resp.getheader("Set-Cookie")
        assert "HttpOnly" in value and "SameSite=Strict" in value
        return value.split(";")[0]
    return json.loads(body) if body else None


def login(env, actor):
    return request(env, "/v1/session", {"assertion": identity(env, actor)})


def sql(env, query, user="postgres"):
    return subprocess.check_output(["psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
                                    "-h", env["FACTORIUM_SOCKET"], "-p", "5432",
                                    "-U", user, "-d", "postgres", "-c", query], text=True).strip()


@contextmanager
def cluster(folder):
    env = dict(os.environ, FACTORIUM_SOCKET=str(folder), FACTORIUM_PORT=str(port()),
               FACTORIUM_WEBHOOK_KEY=secrets.token_hex(32), FACTORIUM_ISSUER_KEY=secrets.token_hex(32))
    path = str(folder / "db")
    subprocess.run(["initdb", "-D", path, "-U", "postgres", "--no-locale", "-E", "UTF8",
                    "--auth-local=trust", "--auth-host=reject"], check=True, stdout=subprocess.DEVNULL)
    opts = f"-p 5432 -h '' -k {folder}"
    subprocess.run(["pg_ctl", "-D", path, "-l", str(folder/"pg.log"), "-o", opts, "-w", "start"],
                   check=True, stdout=subprocess.DEVNULL)
    try:
        yield env
    finally:
        subprocess.run(["pg_ctl", "-D", path, "-m", "fast", "-w", "stop"], check=True,
                       stdout=subprocess.DEVNULL)


def test_identity(env):
    request(env, ROOT, expected=401)
    for claims in [{"iss":"wrong"}, {"aud":"wrong"}, {"amr":[]}, {"exp":1}]:
        request(env, "/v1/session", {"assertion":identity(env,"viewer",**claims)},expected=401)
    code = identity(env, "operator")
    cookie = request(env, "/v1/session", {"assertion":code})
    request(env, "/v1/session", {"assertion":code}, expected=401)
    viewer = login(env,"viewer")
    assert request(env,ROOT,cookie=viewer)["role"] == "viewer"
    request(env,"/v1/projects/private",cookie=viewer,expected=403)
    request(env,ROOT,cookie=login(env,"outsider"),expected=403)
    data = {"expected":1,"open":False,"reason":"maintenance","key":"close-1"}
    for actor in [viewer,login(env,"editor"),login(env,"maintainer")]:
        request(env,ROOT,data,actor,403)
    request(env,ROOT,data,cookie,403,{"X-Factorium":""})
    with ThreadPoolExecutor(4) as pool:
        results=list(pool.map(lambda _: request(env,ROOT,data,cookie),range(4)))
    assert all(r["version"]==2 for r in results)
    assert request(env,ROOT,data,cookie)["version"] == 2
    request(env,ROOT,dict(data,key="close-2"),cookie,409)
    request(env,ROOT,dict(data,open=True),cookie,409)
    assert not request(env,ROOT,cookie=viewer)["open"]
    assert sql(env,"SELECT count(*) FROM audit WHERE action='admission.changed'") == "1"
    assert sql(env,"SELECT count(*) FROM outbox WHERE topic='admission.changed'") == "1"
    assert sql(env,"SELECT count(*) FROM projects","factorium_app") == "0"
    assert sql(env,"SELECT count(*) FROM audit WHERE action='denied'") != "0"
    request(env,ROOT,dict(data,key="reopen",open=True,expected=2),cookie)
    assert sql(env, "BEGIN; SET LOCAL factorium.tenant='fixture_tenant'; SET LOCAL factorium.project='private'; SELECT count(*) FROM projects; ROLLBACK", "factorium_app")=="1"
    sql(env,"UPDATE sessions SET expires=now() WHERE actor='viewer'")
    request(env,ROOT,cookie=viewer,expected=401)
    print("PASS F03 identity, scope, replay, stale writes, audit and outbox",flush=True)


ISSUE=json.loads(Path("config/local-pilot.json").read_text())["issue"]


def deliver(env,delivery="d1",issue=ISSUE,expected=200,installation="fixture",age=0,path=ROOT,bad=False):
    timestamp=str(int(time.time())-age)
    message=f"{PROJECT}\n{installation}\n{delivery}\n{timestamp}\n"+json.dumps(issue)
    key=env["FACTORIUM_WEBHOOK_KEY"]
    signature=hmac.digest(key.encode(),message.encode(),"sha256").hex()
    return request(env,path+"/webhook",issue,expected=expected,headers={
        "X-Installation":installation,"X-Delivery":delivery,"X-Timestamp":timestamp,
        "X-Signature":"0"*64 if bad else signature})


def test_intake(env):
    deliver(env,bad=True,expected=401)
    deliver(env,age=301,expected=401)
    deliver(env,installation="unknown",expected=403)
    deliver(env,path="/v1/projects/private",expected=403)
    deliver(env,issue=dict(ISSUE,id="real"),expected=422)
    with ThreadPoolExecutor(10) as pool:
        results=list(pool.map(lambda _:deliver(env),range(10)))
    assert all(r==results[0] for r in results)
    deliver(env,"retry")
    assert sql(env,"SELECT count(*) FROM work_items")=="1"
    assert sql(env,"SELECT count(*) FROM revisions")=="1"
    assert sql(env,"SELECT count(*) FROM outbox WHERE topic='issue.received'")=="1"
    deliver(env,issue=dict(ISSUE,revision=2),expected=409)
    deliver(env,"edited",dict(ISSUE,problem="changed"),409)
    assert request(env,ROOT+"/work-items",cookie=login(env,"viewer"))["issue"]==ISSUE
    request(env,ROOT+"/work-items",cookie=login(env,"outsider"),expected=403)
    print("PASS F04 signed intake, ten concurrent deliveries, revision conflicts",flush=True)


def test_revisions(env):
    deliver(env,"third",dict(ISSUE,revision=3))
    deliver(env,"second",dict(ISSUE,revision=2))
    assert sql(env,"SELECT revision FROM work_items")=="3"
    assert sql(env,"SELECT count(*) FROM revisions")=="3"
    assert sql(env,"SELECT has_table_privilege('factorium_app','revisions','UPDATE')")=="f"


def start(env,cookie,key="first"):
    return request(env,ROOT+"/runs",dict(key=key,expected=1,reason="Verify AC3"),cookie,202)["id"]


def wait_phase(env,url,cookie,phase):
    deadline=time.monotonic()+40
    while time.monotonic()<deadline:
        view=request(env,url,cookie=cookie)
        if view["phase"]==phase and view["fresh"]:
            return view
        time.sleep(.15)
    raise RuntimeError(f"Missing {phase}, last phase {view['phase']}")


def stream(env,url,cookie,cursor,count):
    conn=http.client.HTTPConnection("127.0.0.1",int(env["FACTORIUM_PORT"]),timeout=8)
    conn.request("GET",url+"/events",headers={"Cookie":cookie,"Last-Event-ID":str(cursor)})
    response=conn.getresponse()
    assert response.status==200
    events=[]
    while len(events)<count:
        line=response.readline()
        assert line
        if line.startswith(b"id:"):
            cursor+=1
            assert int(line[3:])==cursor
        if line.startswith(b"data:"):
            event=json.loads(line[5:])
            assert event["seq"]==cursor
            events.append(event)
    conn.close()
    return events


def test_projection(env,worker):
    operator=login(env,"operator")
    run=start(env,operator)
    assert start(env,operator)==run
    url=ROOT+"/runs/"+run
    viewer=login(env,"viewer")
    view=wait_phase(env,url,viewer,"waiting")
    assert len(view["patches"])==2 and view["subject"] and not view["receipt"]
    events=view["events"]
    assert stream(env,url,viewer,0,2)+stream(env,url,viewer,2,len(events)-2)==events
    request(env,url+"/events",cookie=viewer,expected=409,headers={"Last-Event-ID":"999"})
    request(env,url+"/events",cookie=login(env,"outsider"),expected=403)
    worker.kill()
    worker.wait()
    assert request(env,url,cookie=viewer)["events"]==events
    sql(env,"UPDATE runs SET observed=now()-interval '31 seconds'")
    assert not request(env,url,cookie=viewer)["fresh"]
    assert json.loads(sql(env,"SELECT json_agg(event ORDER BY seq) FROM events"))==events
    print("PASS F05 ordered projection, stream disconnect, cursor recovery and worker loss",flush=True)
    return url,view


def run(binary, folder):
    with cluster(folder) as env:
        for _ in range(2):
            subprocess.run([binary,"migrate"],env=env,check=True)
        assert sql(env, "SELECT to_regclass('public.projects')") == "projects", "missing project migration"
        grpc=port()
        env["FACTORIUM_TEMPORAL_PORT"]=str(grpc)
        server=[args.temporal,"server","start-dev","--headless","--ip","127.0.0.1",
                "--port",str(grpc),"--db-filename",folder/"history.db"]
        worker_cmd=["target/debug/factorium-experiment","worker",folder/"effects.db"]
        with process(server,env,subprocess.DEVNULL) as temporal:
            await_port(temporal,grpc)
            with process(worker_cmd,env,None) as worker, process([binary,"serve"],env,None) as app:
                await_port(app,int(env["FACTORIUM_PORT"]))
                if args.demo:
                    deliver(env)
                    run_id=start(env,login(env,"operator"))
                    base="http://127.0.0.1:"+env["FACTORIUM_PORT"]
                    print("Replay",base,flush=True)
                    for actor in ["viewer","operator","maintainer","admin"]:
                        print(actor,base+"/?run="+run_id+"#"+identity(env,actor),flush=True)
                    app.wait()
                    return
                test_identity(env)
                test_intake(env)
                url,review=test_projection(env,worker)
                with process(worker_cmd,env,None):
                    assert wait_phase(env,url,login(env,"viewer"),"waiting")["events"]==review["events"]
                    if args.browser:
                        browser_env=dict(os.environ,FACTORIUM_PORT=env["FACTORIUM_PORT"],
                                         RUN=review["id"],ASSERTION=identity(env,"viewer"))
                        subprocess.run(["npm","--prefix","apps/console","test"],env=browser_env,check=True)
                    test_revisions(env)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Python assertions must be enabled")
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",default="target/debug/factorium")
    parser.add_argument("--temporal",default=".factorium/bin/temporal")
    parser.add_argument("--demo",action="store_true")
    parser.add_argument("--browser",action="store_true")
    args=parser.parse_args()
    started=time.monotonic()
    with tempfile.TemporaryDirectory(dir="/tmp",prefix="fctr-") as path:
        run(args.binary,Path(path))
    print(f"Completed in {time.monotonic()-started:.2f}s")
