'use strict';
const assert=require('node:assert/strict');
module.exports=async function checkMarker(p,session){
    const selector='nav .nav-item[aria-current=page]';
    assert.equal(await p.locator(selector).count(),1);
    await p.locator(selector).evaluate(async el=>{
        await document.fonts.ready;
        await new Promise(done=>requestAnimationFrame(done));
        await Promise.allSettled(el.getAnimations({subtree:true}).map(a=>a.finished));
    });
    const {root}=await session.send('DOM.getDocument',{depth:0});
    const {nodeId}=await session.send('DOM.querySelector',{nodeId:root.nodeId,selector});
    const {node}=await session.send('DOM.describeNode',{nodeId,depth:1});
    const marker=node.pseudoElements?.find(n=>n.pseudoType==='after');
    assert.ok(marker,'missing active navigation indicator');
    const box=async backendNodeId=>(await session.send('DOM.getBoxModel',{backendNodeId})).model.border;
    const [tab,bar]=await Promise.all([box(node.backendNodeId),box(marker.backendNodeId)]);
    const rail=await p.evaluate(()=>matchMedia('(min-width:1000px)').matches);
    const axis=rail?1:0;
    const center=q=>(q[axis]+q[axis+4])/2;
    const error=Math.abs(center(tab)-center(bar));
    assert.ok(error<=1,'indicator off center by '+error+' CSS px');
    assert.ok(rail?Math.abs(tab[0]-bar[0])<=1:Math.abs(tab[5]-bar[5])<=1);
    assert.ok(rail?bar[5]-bar[1]>bar[2]-bar[0]:bar[2]-bar[0]>bar[5]-bar[1]);
    return error;
}
