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
    const artifact = path.join(home, "deployments/artifacts/sample");
    fs.mkdirSync(artifact, {recursive:true});
    fs.writeFileSync(path.join(artifact, "worker"), "#!/bin/sh\nexit 0\n", {mode:0o755});
    run("do", "agent.deploy", "sample", "--text", JSON.stringify({
      name:"sample", runtime:"example", kind:"service", command:"worker", start:false
    }));
    const jobs = path.join(home,"factory/installed/operator/jobs");
    fs.mkdirSync(jobs,{recursive:true});
    fs.writeFileSync(path.join(jobs,"demo-job.json"),JSON.stringify({
      fingerprint:"example",sandbox:"",report:{name:"demo-job",status:"completed",stage:"run",cleanup:"clear",output:"private-output"}
    }));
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
    try {
      await page.goto("http://" + addr + "/?tab=features");
      await el("#capabilities summary").first().waitFor();
      assert.match(await el("#features-board").innerText(),/No per-agent sandbox/);
    } finally {
      resumeCapacity();
    }
    await el("#features-list li").first().waitFor({state:"attached"});
    await el("#device-state").filter({hasText:"Device online"}).waitFor();
    assert.match(await el("#features-board").innerText(),/Operator A2C/);
    assert.match(await el("#capabilities summary").filter({hasText:"agent.deployments"}).innerText(),/Policy denied/);
    assert.match(await el("#inference-state").textContent(),/Stub \/ Test only/);
    assert.equal(await el("#profile-name").textContent(),"Development");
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
      for (const id of ["desktop","features","agents","device","files","talk"]) {
        await tab(id);
        if (id === "files") {
          await el('[data-name$=".txt"]').click();
          await el("#source-lines").filter({hasText:"<b>literal</b>"}).waitFor();
          assert.equal(await el("#source-lines b").count(),0);
          await el('[data-name="run-27.log"]').click();
          await el("#source-lines").filter({hasText:"disk full"}).waitFor();
        }
        if (id === "features") await el("#capabilities summary").first().waitFor();
        if (id === "agents") {
          await el("#doors li").first().waitFor();
          await el("#factory-jobs li").filter({hasText:"demo-job"}).waitFor();
          assert.match(await el("#factory-jobs").innerText(),/completed · run · cleanup clear/);
          assert.doesNotMatch(await el("#factory-jobs").innerText(),/private-output/);
          await el("#deployments li").filter({hasText:"sample"}).waitFor();
          assert.match(await el("#deployments").innerText(),/service · prepared/);
          assert.doesNotMatch(await el("#deployments").innerText(),/artifacts|worker/);
        }
        if (id === "device") assert.match(await el("#evaluation").innerText(),/Collection off/);
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),id+" at "+width);
        assert.ok(await el("#tabs-more").evaluate(button => button.hidden ||
          button.getBoundingClientRect().bottom <= button.closest("header").getBoundingClientRect().bottom));
        assert.ok(await el(".tab.is-on").evaluate(tab => tab.scrollWidth <= tab.clientWidth + 1));
        if (width === 320 || width === 1280 || width === 901)
          await page.screenshot({path:path.join(screenshots,id+"-"+width+".png")});
      }
      assert.equal(await el("#prompt").inputValue(),"Unsent draft");
    }
    // Intercept all provider writes. No key or probe ever goes to an external service.
    await tab("device");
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
