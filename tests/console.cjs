// Browser regression check for the actual embedded console on a disposable stub home.
// Run after cargo build with playwright-core available and CHROME_BIN set.
const assert = require("node:assert/strict");
const {spawn, execFileSync} = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const {once} = require("node:events");
const {createServer} = require("node:net");
const {chromium} = require("playwright-core");

async function test() {
  const bin = path.resolve("target/debug/useless");
  const root = fs.mkdtempSync(path.resolve("target/console-"));
  const home = path.join(root, "home");
  const trusted = path.join(root, "trusted");
  const run = (...args) => execFileSync(bin, ["--home",home,...args]);
  const screenshots = path.resolve("target/console-checks");
  fs.mkdirSync(screenshots, {recursive:true});
  let web, browser, page;
  try {
    fs.cpSync("trusted", trusted, {recursive:true});
    run("--trusted",trusted,"init");
    run("boot");
    fs.writeFileSync(path.join(home,"wifi.stub"),"lab\n");
    fs.writeFileSync(path.join(home,"capacity.stub"), "ram_kb 16777216\ncpu_count 8\ndisk_free_bytes 4294967296\n");
    fs.writeFileSync(path.join(home,"features.json"), JSON.stringify({disabled:["factory-publish"],max_parallel_jobs:2}));
    const artifact = path.join(home, "deployments/artifacts/sample");
    fs.mkdirSync(artifact, {recursive:true});
    fs.writeFileSync(path.join(artifact, "worker"), "#!/bin/sh\nexit 0\n", {mode:0o755});
    run("do", "agent.deploy", "sample", "--text", JSON.stringify({
      name:"sample", runtime:"example", kind:"service", command:"worker", start:false
    }));
    const jobs = path.join(home,"factory/installed/operator/jobs");
    fs.mkdirSync(jobs,{recursive:true});
    const seed = (name,status,verified,cleanup,offset) => {
      const submitted_ms=Date.now()-offset;
      fs.writeFileSync(path.join(jobs,name+".json"),JSON.stringify({fingerprint:"example",sandbox:"",
        report:{name,status,stage:"run",cleanup,verified,output:"private-output",error:status==="failed"?"private-error":null,
          started_ms:submitted_ms+400,submitted_ms,finished_ms:submitted_ms+5200,backend:"docker",isolation:"container",tool:"sandbox.run",
          ...(name==="export-check" ? {telemetry:"queued",language:"node"} : {}),
          ...(name==="log-review" ? {backend:"gvisor",isolation:"gvisor",language:"go"} : {}),
          ...(name==="demo-job" ? {provision_retries:1,resource_samples:[
            {cpu_usec:0,memory_peak_bytes:0,id:"private-sandbox"},
            {cpu_usec:42000,memory_peak_bytes:8388608}]} : {}),
          ...(name==="demo-job" ? {tool:"factory.execute",verification:"passed",telemetry:"exported",agent_calls:4,estimated_cost_micros:4800,dependency_count:7,inventory_partial:true,attempt:2,max_attempts:3,stage:"attest",quality:{integration_passed:2,slowest_case_ms:250,mutations_killed:1}} : {}),
          steps:["sandbox.create","upload","test","run","sandbox.remove"].map((action,i)=>({
            action,status:i===0?"created":i===4?"removed":"passed",duration_ms:800,at_ms:submitted_ms+1200+i*800
          }))}
      }));
    };
    seed("export-check","completed",true,"clear",140000);
    seed("cleanup-check","interrupted",null,"unknown",120000);
    seed("log-review","failed",false,"clear",80000);
    seed("demo-job","completed",true,"clear",6000);
    const ops=path.join(jobs,"..","operations");
    fs.mkdirSync(ops);
    fs.writeFileSync(path.join(ops,"release.json"),JSON.stringify({
      program:"refunds",name:"release",action:"factory.objective",status:"completed",submitted_ms:Date.now()-8000,
      service:{status:"active",storage:"postgresql",backup_action:"service-verify",backup:{sha256:"private-pin",restore_drill:"passed"}},finished_ms:Date.now()-6000,
      request:{goal:"private-objective"},output:"private-output",changes:{refunds:"private-change"},
      timeline:{"verify-refunds":{job:"demo-job",duration_ms:5000,status:"completed",agent_calls:4,estimated_cost_micros:4800}}
    }));
    for (const [section,item] of Object.entries({
      schedules:{blocked:true,reason:"schedule_changed",next_action:"renegotiate"},
      budgets:{day:Math.floor(Date.now()/86400000),calls:4,cost_micros:4800,objectives:1,reservations:{"private-op":true}},
      releases:{health:"passed",percent:10,candidate:{sample:"new"},traffic:{samples:8,failed:1,slow:1,decision:"paused"},
        incidents:[{cause:"output_mismatch",recovery:"rolled_back",status:"repaired",detected_ms:Date.now()-8000,operation:"private-incident"}]}
    })) {
      const folder=path.join(jobs,"..",section);
      fs.mkdirSync(folder,{recursive:true});
      fs.writeFileSync(path.join(folder,"refunds.json"),JSON.stringify(item));
    }
    fs.writeFileSync(path.join(home,"factory/interfaces.json"),JSON.stringify([{label:"Runtime UI",url:"https://dashboard.example.org/"}]));
    fs.copyFileSync("examples/bench/run-27.log",path.join(home,"workspace/run-27.log"));
    fs.writeFileSync(path.join(home,"workspace","a".repeat(80)+".txt"),"<b>literal</b>\n" + "0123456789".repeat(32));
    const port = createServer().listen(0,"127.0.0.1");
    await once(port,"listening");
    const addr = "127.0.0.1:" + port.address().port;
    port.close();
    await once(port,"close");
    web = spawn(bin, ["--home",home,"web","--listen",addr], {detached:true,stdio:["ignore","pipe","inherit"]});
    await Promise.race([once(web.stdout,"data"),once(web,"exit").then(() => {throw Error("Listener failed");})]);
    browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
    page = await browser.newPage({reducedMotion:"reduce"});
    const errors = [];
    page.on("pageerror", error => {errors.push(error.message); console.error(error.message);});
    page.setDefaultTimeout(12000);
    const el = selector => page.locator(selector);
    const tab = async id => {
      await el("#tab-"+id).click();
      await el("#tab-"+id+"[aria-pressed=true]").waitFor();
      if (id !== "talk") await el("#panel-"+id).waitFor();
    };
    // Hold the capacity request to ensure it cannot block permission discovery.
    let resumeCapacity;
    const delayedCapacity = new Promise(resolve => {resumeCapacity = resolve;});
    await page.route("**/api/features", async route => {
      await delayedCapacity;
      await route.continue();
    }, {times:1});
    // The first status read stalls. Discovery and the clock must still start.
    await page.addInitScript(()=>{
      const original=window.fetch;
      window.fetch=(url,options)=>{
        if (url!=="/api/status?view=console") return original(url,options);
        window.fetch=original;
        return new Promise((_,reject)=>{
          options.signal.addEventListener("abort",()=>reject(options.signal.reason),{once:true});
        });
      };
    });
    try {
      await page.goto("http://" + addr + "/?tab=features");
      await el("#capabilities summary").first().waitFor();
      assert.match(await el("#features-board").innerText(),/No per-agent sandbox/);
    } finally {
      resumeCapacity();
    }
    await el("#features-list li").first().waitFor({state:"attached"});
    assert.match(await el("#capacity-note").textContent(),/Large · 2 parallel jobs · 8 total/);
    assert.match(await el("#features-list li").filter({hasText:"factory-publish"}).textContent(),/Off by operator/);
    await el("#device-state").filter({hasText:"Retrying"}).waitFor();
    assert.match(await el("#utc-clock").innerText(),/^\d{2}:\d{2} UTC$/);
    await el("#device-state").filter({hasText:"Device online"}).waitFor();
    const statusURL="http://"+addr+"/api/status";
    const full=await (await page.request.get(statusURL)).json();
    const compact=await (await page.request.get(statusURL+"?view=console")).json();
    for (const key of ["wifi","mail","secrets","self","time"]) {
      assert.ok(key in full);
      assert.ok(!(key in compact));
    }
    for (const key of ["health","disk","network","guests","provider"]) assert.ok(key in compact);
    assert.match(await el("#features-board").innerText(),/Operator A2C/);
    assert.match(await el("#capabilities summary").filter({hasText:"agent.deployments"}).innerText(),/Policy denied/);
    await el("#tool-find").fill("Agent.Deployments");
    await el("#tool-access").selectOption("policy_denied");
    assert.equal(await el("#capabilities li:visible").count(),1);
    await el("#tool-access").selectOption("available");
    assert.match(await el("#tool-count").innerText(),/No matches/);
    await el("#tool-access").selectOption("all");
    await el("#tool-find").fill("factory.progress");
    assert.ok(await el("#capabilities li:visible").count()>0);
    await el("#tool-find").fill("");
    assert.match(await el("#inference-state").textContent(),/Stub \/ Test only/);
    assert.equal(await el("#profile-name").textContent(),"Development");
    await tab("factory");
    await el("#factory-jobs li").filter({hasText:"demo-job"}).waitFor();
    assert.equal(await el("#factory-jobs li").count(),4);
    await el("#job-find").fill("Node.js");
    assert.equal(await el("#factory-jobs li").count(),1);
    assert.match(await el("#job-report").innerText(),/Language[\s\S]*Node.js/);
    await el("#job-find").fill("");
    assert.equal(await el("#work-count").innerText(),"2");
    assert.equal(await el("#export-count").innerText(),"1");
    assert.ok(await el('[data-view="active"]').isDisabled());
    await el('[data-view="work"]').click();
    assert.equal(await el("#factory-jobs li").count(),2);
    assert.ok(await el("#factory-jobs button").first().evaluate(n=>n===document.activeElement));
    await el("#job-kind").selectOption("cleanup");
    assert.equal(await el("#factory-jobs li").count(),1);
    assert.match(await el("#job-report").innerText(),/cleanup-check/);
    await el('[data-view="export"]').click();
    assert.equal(await el("#factory-jobs li").count(),1);
    assert.match(await el("#job-report").innerText(),/Telemetry queued/);
    await el('[data-view="delivery"]').click();
    assert.ok(await el("#delivery-window summary").evaluate(n=>n===document.activeElement));
    const health=await el("#delivery-window").innerText();
    for (const text of ["PostgreSQL","Restore drill passed","Last service status active at","Maintenance paused","schedule changed","Traffic paused","Stable release serving all traffic","Last backup activity","repaired","0.004800"]) assert.ok(health.includes(text),health);
    assert.doesNotMatch(health,/private/);
    await el("#delivery-window summary").click();
    await el("#program-window summary").click();
    assert.match(await el("#program-outcomes").innerText(),/1 of 1 finished objectives.*USD 0\.004800/);
    assert.match(await el("#program-timeline").innerText(),/Stable release serving all traffic/);
    assert.doesNotMatch(await el("#program-timeline").innerText(),/Canary 10%/);
    assert.match(await el("#program-trend").innerText(),/verify/);
    await el("#program-timeline button").click();
    assert.ok(await el("#job-details").evaluate(n=>document.activeElement===n));
    assert.match(await el("#job-details").innerText(),/Mutations detected/);
    assert.match(await el("#job-report").innerText(),/Provisioning retries[\s\S]*1/);
    assert.deepEqual(await el(".resource-list li").allTextContents(),[
      "CPU time 0 µs · Peak memory 0 B","CPU time 42 ms · Peak memory 8 MiB"]);
    assert.doesNotMatch(await el("#program-window").innerText(),/private/);
    await el("#program-window summary").click();
    await el("#job-window summary").click();
    const [download]=await Promise.all([page.waitForEvent("download"),el("#metrics-export").click()]);
    const snapshot=fs.readFileSync(await download.path(),"utf8");
    const {gauges}=JSON.parse(snapshot);
    assert.equal(gauges.stage_verify_ms,5000);
    assert.equal(gauges.objectives_accepted,1);
    assert.equal(gauges.objectives_finished,1);
    assert.equal(gauges.cost_per_accepted_change_micros,4800);
    assert.doesNotMatch(snapshot,/private|demo-job|refunds/);
    assert.equal(await el("#job-measures strong").count(),6);
    assert.equal(gauges.sandbox_docker_cpu_usec_mean,21000);
    assert.equal(await el("#runtime-samples li").count(),2);
    const docker=await el("#runtime-samples li").filter({hasText:"Docker",hasNotText:"gVisor"}).innerText();
    assert.match(docker,/2 samples · Mean 21 ms · p95 42 ms/);
    assert.match(docker,/2 samples · Mean 4 MiB · p95 8 MiB/);
    assert.match(await el("#runtime-samples li").filter({hasText:"gVisor"}).innerText(),/No samples/);
    assert.match(await el("#job-breakdown").textContent(),/Latest 4 jobs/);
    await el("#job-window summary").click();
    await el("#engine-inspector summary").click();
    await el("#engine-route").selectOption("gvisor");
    assert.match(await el("#engine-help").textContent(),/runsc/);
    await el("#engine-route").selectOption("");
    assert.match(await el("#factory-budget").innerText(),/2 parallel jobs/);
    assert.equal(await el("#engine-links a").getAttribute("href"),"https://dashboard.example.org/");
    assert.equal(await el("#engine-links a").getAttribute("rel"),"noopener noreferrer");
    await el("#engine-check").click();
    await el("#engine-config").filter({hasText:"No usable runtime profile"}).waitFor();
    await el("#engine-route").selectOption("microvm");
    assert.equal(await el("#engine-status").innerText(),"Connection unchecked");
    await el("#engine-check").click();
    await el("#engine-config").filter({hasText:"No approved profile for this route"}).waitFor();
    await el("#engine-route").selectOption("");
    assert.equal(await el("#engine-status").innerText(),"Connection unchecked");
    assert.equal(await el("#factory-jobs li").count(),4);
    const profile = path.join(home,"factory/runtime.json");
    // Change the selected profile without contacting either runtime.
    for (const backend of ["openshell","docker","kata"]) {
      fs.writeFileSync(profile,JSON.stringify({backend,image:"test",inline_python:true,
        gateway:backend!=="openshell"?"/var/run/docker.sock":"local"}));
      await el("#factory-refresh").click();
      await el("#engine-help").filter({hasText:backend==="kata"?"microVM":backend==="docker"?"local Linux engine":"openshell term"}).waitFor();
    }
    fs.unlinkSync(profile);
    await el("#factory-refresh").click();
    await el("#engine-name").filter({hasText:"Not configured"}).waitFor();
    await el("#engine-inspector summary").click();
    await el("#factory-pause").click();
    assert.match(await el("#factory-note").innerText(),/Paused/);
    await el("#factory-pause").click();
    await el('[data-jobs="attention"]').click();
    assert.equal(await el("#factory-jobs li").count(),3);
    await el("#job-find").fill("export queued");
    assert.equal(await el("#factory-jobs li").count(),1);
    assert.match(await el("#job-report .job-state.good").innerText(),/completed/i);
    assert.match(await el("#job-report").innerText(),/Telemetry queued for retry/);
    await el("#job-find").fill("log-review");
    assert.match(await el("#job-report").innerText(),/Mismatch/);
    assert.doesNotMatch(await el("#panel-factory").innerText(),/private-error|private-output|fingerprint/);
    await el("#job-find").fill("check cleanup");
    // A delayed or failed read must never revive an earlier confirmation.
    const holdRead = async trigger => {
      let held;
      const ready = new Promise(resolve=>{held=resolve;});
      await page.route("**/api/factory",route=>held(route),{times:1});
      await trigger.click();
      return ready;
    };
    const pause=el("#factory-pause"), refresh=el("#factory-refresh");
    await el("#job-action").click();
    const delayed=await holdRead(refresh);
    assert.ok(await el("#job-apply").isDisabled());
    await pause.click();
    assert.ok(await el("#job-confirm").isHidden());
    await delayed.fulfill({status:503,json:{error:"unavailable"}});
    assert.ok(await el("#job-action").isDisabled());
    assert.ok(await el("#factory-alert").isHidden());
    const resuming=await holdRead(pause);
    assert.ok(await el("#job-action").isDisabled());
    await resuming.fulfill({status:503,json:{error:"unavailable"}});
    await el("#factory-alert").filter({hasText:"last snapshot"}).waitFor();
    assert.ok(await el("#job-action").isDisabled());
    await page.route("**/api/factory",route=>route.fulfill({status:403,json:{error:"denied"}}),{times:1});
    await refresh.click();
    await el("#factory-alert").filter({hasText:"access denied"}).waitFor();
    assert.ok(await el("#factory-snapshot").isHidden());
    await refresh.click();
    await el("#job-action").click();
    await el("#job-back").click();
    await el("#job-action").click();
    await el("#job-apply").click();
    await el("#job-feedback").filter({hasText:"cleanup-check (Operator) · cleanup confirmed"}).waitFor();
    await el("#job-find").fill("");
    await el('[data-jobs="all"]').click();
    await el("#factory-jobs button").filter({hasText:"demo-job"}).click();
    assert.match(await el("#job-report").innerText(),/Independent checks[\s\S]*passed[\s\S]*2 of 3[\s\S]*exported/i);
    assert.match(await el("#job-report").innerText(),/Requested isolation[\s\S]*container/i);
    assert.match(await el("#job-report").innerText(),/Agent calls[\s\S]*USD 0\.004800[\s\S]*Partial inventory/i);
    await tab("talk");
    await el("#prompt").fill("Read run-27.log");
    await page.keyboard.press("Enter");
    await el(".agent.line").filter({hasText:"stub heard"}).waitFor();
    assert.ok(await el("#check-card").isHidden());
    await el("#prompt").fill("Write missing.txt");
    await el("#send").click();
    await el("#check-card").filter({hasText:"Report missing"}).waitFor();
    await el("#check-inspect").click();
    await el("#tab-files[aria-pressed=true]").waitFor();
    await page.goBack();
    await el("#tab-talk[aria-pressed=true]").waitFor();
    await el("#prompt").fill("Unsent draft");
    for (const width of [1280,901,900,390,320]) {
      await page.setViewportSize({width,height:width < 400 ? 844 : 740});
      for (const id of ["desktop","features","agents","device","factory","files","talk"]) {
        await tab(id);
        if (id === "files") {
          await el('[data-name$=".txt"]').click();
          await el("#source-lines").filter({hasText:"<b>literal</b>"}).waitFor();
          assert.equal(await el("#source-lines b").count(),0);
          await el('[data-name="run-27.log"]').click();
          await el("#source-lines").filter({hasText:"disk full"}).waitFor();
        }
        if (id === "factory"){
          await el("#job-details h2").filter({hasText:"demo-job"}).waitFor();
          assert.equal(await el("#job-report .job-timeline li").count(),5);
          await el("#job-window summary").click();
          assert.ok(await el("#runtime-history").evaluate(n=>n.scrollWidth<=n.clientWidth+1));
          await el("#job-window summary").click();
          assert.ok(await el("#panel-factory").evaluate(n=>n.scrollWidth<=n.clientWidth+1));
          await el("#panel-factory").evaluate(n=>{n.scrollTop=0;});
        }
        if (id === "features") await el("#capabilities summary").first().waitFor();
        if (id === "agents") {
          await el("#doors li").first().waitFor();
          assert.equal(await el("#panel-agents #factory-jobs").count(),0);
          await el("#deployments li").filter({hasText:"sample"}).waitFor();
          assert.match(await el("#deployments").innerText(),/service · prepared/);
          assert.doesNotMatch(await el("#deployments").innerText(),/artifacts|worker/);
        }
        if (id === "device") {
          assert.match(await el("#evaluation").innerText(),/Collection off/);
          assert.match(await el("#health-note").innerText(),/Last read/);
          assert.match(await el("#health-list").innerText(),/CPUs[\s\S]*Memory available[\s\S]*Disk free[\s\S]*Workspace used/);
        }
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),id+" at "+width);
        assert.ok(await el("#tabs-more").evaluate(button => button.hidden ||
          button.getBoundingClientRect().bottom <= button.closest("header").getBoundingClientRect().bottom));
        assert.ok(await el(".tab.is-on").evaluate(tab => tab.scrollWidth <= tab.clientWidth + 1));
        if (width === 320 || width === 1280 || width === 901)
          await page.screenshot({path:path.join(screenshots,id+"-"+width+".png")});
      }
      assert.equal(await el("#prompt").inputValue(),"Unsent draft");
    }
    // Revoked callers share a display label and may have used the same job name.
    for (const name of ["first","second"]) {
      const dir=path.join(home,"factory/installed/caller-private-"+name);
      fs.mkdirSync(path.join(dir,"jobs"),{recursive:true});
      fs.mkdirSync(path.join(dir,"operations"));
      const job=fs.readFileSync(path.join(jobs,"demo-job.json"),"utf8");
      fs.writeFileSync(path.join(dir,"jobs/demo-job.json"),job.replace('"attest"','"'+name+'"'));
      fs.writeFileSync(path.join(dir,"operations/task.json"),JSON.stringify({
        program:name,name:"task",status:"failed",action:"factory.objective",reason:"private-reason",
        submitted_ms:Date.now()-12000,finished_ms:Date.now()-9000,next_action:"check_capacity",
        timeline:{test:{status:"failed",job:"demo-job",agent_calls:1},prepare:{status:"completed",job:"old-job"}}
      }));
    }
    const monitor=await (await page.request.get("http://"+addr+"/api/factory")).json();
    assert.doesNotMatch(JSON.stringify(monitor),/private/);
    assert.equal(monitor.metrics.gauges.objectives_finished,3);
    assert.equal(monitor.metrics.gauges.objectives_accepted,1);
    assert.equal(monitor.metrics.gauges.cost_per_accepted_change_micros,undefined);
    await tab("factory");
    await el("#program-window summary").click();
    await el("#program-timeline li").filter({hasText:"Former caller"}).first().waitFor();
    assert.match(await el("#program-outcomes").innerText(),/1 of 3 finished objectives.*unpriced/);
    assert.match(await el("#program-note").innerText(),/2 failed/);
    for (const name of ["first","second"]) {
      const item=el("#program-timeline li").filter({hasText:name+" · task"});
      assert.match(await item.innerText(),/Job unavailable in this view/);
      assert.match(await item.innerText(),/Check worker slots/);
      await item.locator("button").click();
      assert.equal(await el("#job-report dt").filter({hasText:"Last stage"}).evaluate(n=>n.nextElementSibling.textContent),name);
    }
    // Freeze polling and check partial snapshots, including denied metric access.
    await pause.click();
    const snapshotView=async change=>{
      await page.route("**/api/factory",route=>route.fulfill({json:{...monitor,metrics:null,...change}}),{times:1});
      await refresh.click();
      await el("#factory-refresh:enabled").waitFor();
    };
    const retained={...monitor.jobs[0],name:"session-step",status:"completed",language:"rust",
      cleanup:"retained",verified:true,resource_samples:null,operation:null,attention:[]};
    const testsOnly={...retained,id:"suite",name:"suite",language:null,cleanup:"clear",test_only:true};
    await snapshotView({jobs:[retained,testsOnly],total:2,analytics:{...monitor.analytics,window:2,
      runtimes:{docker:monitor.analytics.runtimes.docker}}});
    await el('[data-jobs="all"]').click();
    await el("#job-find").fill("retained");
    assert.match(await el("#job-report").innerText(),/intentionally open for reuse/);
    assert.match(await el("#job-report").innerText(),/Rust/);
    assert.ok(await el("#job-action").isHidden());
    assert.equal(await el("#work-count").innerText(),"0");
    assert.match(await el("#runtime-scope").textContent(),/No comparison yet/);
    await el("#job-find").fill("test-only");
    assert.match(await el("#job-report").innerText(),/Tests only · No install or worker run/);
    assert.doesNotMatch(await el("#job-report").innerText(),/Output check/);
    await el("#job-find").fill("");
    const queued={...monitor.jobs[0],status:"queued",attention:[],cleanup:"not_started",verified:null};
    await snapshotView({jobs:[queued],total:1,operations:[{...monitor.operations[0],status:"waiting",next_ms:Date.now()+5000}]});
    assert.ok(await el("#program-outcomes").isHidden());
    assert.ok(await el("#metrics-export").evaluate(n=>n.hidden));
    assert.match(await el("#program-timeline").innerText(),/Next check/);
    await el('[data-view="active"]').focus();
    await page.keyboard.press("Enter");
    assert.ok(await el('[data-jobs="active"][aria-pressed=true]').isVisible());
    assert.equal(await el("#factory-jobs li").count(),1);
    const empty={jobs:[],operations:[],overview:[],analytics:{window:0},program_count:0,total:0};
    await snapshotView({...empty,unreadable:1});
    assert.match(await el("#factory-alert").innerText(),/Counts may be incomplete/);
    assert.match(await el("#jobs-empty").innerText(),/No readable jobs/);
    await snapshotView(empty);
    assert.ok(await el("#factory-quick").isHidden());
    assert.ok(await el("#job-window").isHidden());
    assert.equal(await el("#runtime-samples li").count(),0);
    assert.match(await el("#jobs-empty").innerText(),/factory.onboard first-run/);
    // Intercept all provider writes. No key or probe ever goes to an external service.
    await tab("device");
    await page.route("**/api/status*",async route=>{
      const status=await (await route.fetch()).json();
      status.health={memory_available_kb:0,memory_total_kb:524288,load:[0,0.5,1]};
      status.disk={error:"private-path"};
      status.network={error:"private-address"};
      await route.fulfill({json:status});
    });
    await page.evaluate(()=>refreshStatus());
    const readings=await el("#health-list").innerText();
    assert.match(readings,/0 B of 512\.0 MiB/);
    assert.match(readings,/0\.00 · 0\.50 · 1\.00/);
    assert.match(readings,/Disk free\s+Unavailable/);
    assert.doesNotMatch(readings,/private|NaN/);
    await page.unroute("**/api/status*");
    await page.route("**/api/status*",route=>route.fulfill({status:503,json:{error:"unavailable"}}));
    await page.evaluate(()=>refreshStatus());
    assert.match(await el("#health-note").innerText(),/Stale readings/);
    await page.unroute("**/api/status*");
    await page.evaluate(()=>refreshStatus());
    const writes = [];
    await page.route("**/api/**", async route => {
      const req = route.request();
      if (req.method() !== "POST") return route.continue();
      const pathname = new URL(req.url()).pathname;
      writes.push(pathname);
      if (pathname === "/api/llm") {
        assert.equal(req.postDataJSON().key,undefined);
        return route.fulfill({json:{...req.postDataJSON(),remote_allowed:true,direct_actions:["llm.configure","llm.probe"]}});
      }
      await route.fulfill({status:403,json:{error:"Denied"}});
    });
    await el("#provider-mode").selectOption("remote");
    await el("#provider-endpoint").fill("http://127.0.0.1:1/v1");
    await el("#provider-model").fill("fixture");
    await el("#provider-key").fill("synthetic-secret");
    await el("#provider-save").click();
    await el("#provider-result").filter({hasText:"Key storage failed"}).waitFor();
    assert.equal(await el("#provider-key").inputValue(),"");
    assert.deepEqual(writes,["/api/llm","/api/secret"]);
    assert.equal(await el("#device-state").innerText(),"Device online");
    assert.deepEqual(errors,[]);
    console.log("Console passed at 1280, 901, 900, 390 and 320 CSS pixels.");
  } catch (error) {
    await page?.screenshot({path:path.join(screenshots,"failure.png")});
    throw error;
  } finally {
    await browser?.close();
    // Only the isolated test listener and its child owner share this group.
    if (web && web.exitCode === null) process.kill(-web.pid,"SIGTERM");
    fs.rmSync(root,{recursive:true,force:true});
  }
}
test().catch(error => {console.error(error); process.exitCode=1;});
