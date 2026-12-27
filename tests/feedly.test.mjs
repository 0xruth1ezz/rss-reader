import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const bridge = readFileSync(new URL("../src/feedly.js", import.meta.url), "utf8");
function session(responses, origin="https://feedly.com") {
  const requests = [];
  const window = {};
  window.top = window;
  const api = vm.runInNewContext("("+bridge+")", {
    window, location:{origin}, AbortSignal, URLSearchParams,
    fetch:async (url, options) => {
      requests.push({url,options});
      return responses.shift();
    }
  });
  return {requests, call: async arg => JSON.parse(JSON.stringify(await api(arg)))};
}

test("reject foreign pages without a request", async () => {
  const s=session([], "https://feedly.com.example");
  assert.equal((await s.call({op:"profile"})).error, "origin");
  assert.equal(s.requests.length,0);
});

test("stay on origin and only return account ID", async () => {
  const s=session([Response.json({id:"u",email:"example@test",extra:"private"})]);
  assert.deepEqual(await s.call({op:"profile"}), {id:"u"});
  const {url,options}=s.requests[0];
  assert.equal(url,"https://feedly.com/v3/profile");
  assert.equal(options.credentials,"same-origin");
  assert.equal(options.redirect,"error");
  assert.ok(!("Authorization" in options.headers));
});

test("report rejected sessions and unexpected login documents",async () => {
  const s=session([new Response("",{status:401}),new Response("",{status:403}),new Response("<html>")]);
  for(const error of ["401","403","format"]) assert.deepEqual(await s.call({op:"folders"}), {error});
});
test("switching accounts suppresses marker write",async () => {
  const s=session([Response.json({id:"other"})]);
  assert.deepEqual(await s.call({op:"mark",user:"u",action:"keepUnread",ids:["e"]}),{error:"account"});
  assert.equal(s.requests.length,1);
});
test("map subscriptions, articles and confirmed markers", async () => {
  const s=session([Response.json([{label:"Dev",feeds:[{title:"Test",id:"feed/example"}]}]),
    Response.json({items:[{id:"e",published:1000,origin:{streamId:"feed/example"},unread:true,
      tags:[{id:"user/u/tag/global.saved"}]}],continuation:"next+"}),
    Response.json({id:"u"}), new Response(null,{status:204})]);
  assert.deepEqual(await s.call({op:"folders"}),{feeds:[{folder:"Dev",key:"feed/example",name:"Test"}]});
  const data=await s.call({op:"articles",user:"u",next:"a+b"});
  assert.equal(new URL(s.requests[1].url).searchParams.get("continuation"),"a+b");
  assert.equal(data.items[0].read,false);
  assert.equal(data.items[0].star,true);
  assert.equal(data.next,"next+");
  assert.deepEqual(await s.call({op:"mark",user:"u",action:"markAsRead",ids:["e"]}),{ok:true});
  assert.deepEqual(JSON.parse(s.requests[3].options.body),{action:"markAsRead",type:"entries",entryIds:["e"]});
});
