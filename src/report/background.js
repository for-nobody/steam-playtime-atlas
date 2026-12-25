// Both stores keep a bounded, decoded sRGB raster. Neither stores input metadata.
const Wallpaper=(()=>{
    const digits=Array.from({length:256},(_,n)=>n.toString(16).padStart(2,'0'));
    const hex=bytes=>Array.from(bytes,b=>digits[b]).join('');
    const digest=async bytes=>hex(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)));
    async function raster(bitmap){
        const scale=Math.min(1,Math.sqrt(1500000/(bitmap.width*bitmap.height)));
        const w=Math.max(1,Math.floor(bitmap.width*scale)),h=Math.max(1,Math.floor(bitmap.height*scale));
        const canvas=document.createElement('canvas');
        canvas.width=w;canvas.height=h;
        const ctx=canvas.getContext('2d');
        ctx.drawImage(bitmap,0,0,w,h);
        const bytes=new Uint8Array(8+4*w*h);
        const fields=new DataView(bytes.buffer);
        fields.setUint32(0,w);fields.setUint32(4,h);
        bytes.set(ctx.getImageData(0,0,w,h).data,8);
        canvas.width=canvas.height=0;
        return bytes;
    }
    function decode(bytes){
        if(!(bytes instanceof Uint8Array)||bytes.length>6000008)throw Error();
        const v=new DataView(bytes.buffer,bytes.byteOffset,bytes.length),w=v.getUint32(0),h=v.getUint32(4);
        if(!w||!h||w>8192||h>8192||bytes.length!==8+w*h*4)throw Error();
        return createImageBitmap(new ImageData(new Uint8ClampedArray(bytes.buffer,bytes.byteOffset+8,w*h*4),w,h));
    }
    async function local(editor,settings){
        const post=body=>editor.post('wallpaper',body);
        if(!settings){
            const {data,blur,opacity,appearance,hintSeen}=await post({action:'load'});
            let image=null;
            if(data){
                if(data.length>12000016||data.length%2)throw Error();
                image=new Uint8Array(data.length/2);
                for(let i=0;i<image.length;i++)image[i]=parseInt(data.slice(i*2,i*2+2),16);
            }
            return {image,blur,opacity,appearance,hintSeen};
        }
        const {image,blur,opacity,appearance}=settings;
        if(!image)return post({action:'settings',blur,opacity,appearance,clear:image===null});
        for(let offset=0;offset<image.length;offset+=15000){
            if(editor.locked)throw Error();
            const part=image.subarray(offset,offset+15000);
            const r=await post({action:'append',offset,data:hex(part)});
            if(r.received!==offset+part.length)throw Error();
        }
        return post({action:'save',blur,opacity,appearance,digest:await digest(image)});
    }
    async function offline(settings){
        const name='PlaytimeAtlas.Appearance';
        const key=await digest(new TextEncoder().encode(location.pathname));
        return new Promise((resolve,reject)=>{
            const request=indexedDB.open(name,1);
            request.onupgradeneeded=()=>request.result.createObjectStore('preferences');
            request.onerror=request.onblocked=()=>reject(Error());
            request.onsuccess=()=>{
                const db=request.result;
                try{
                    const tx=db.transaction('preferences',settings?'readwrite':'readonly');
                    const store=tx.objectStore('preferences'),get=store.get(key);
                    get.onsuccess=()=>{
                        if(!settings)return;
                        // Patch only these keys. A hint or language change must
                        // never resurrect an image cleared by a different tab.
                        try{
                            const next={...get.result,...settings};
                            if(settings.image===undefined)next.image=get.result?.image;
                            store.put(next,key);
                        }catch(e){tx.abort();reject(e);}
                    };
                    tx.oncomplete=()=>resolve(settings?null:get.result);
                    tx.onabort=tx.onerror=()=>reject(Error());
                }catch(e){reject(e);}
                finally{db.close();}
            };
        });
    }
    return {raster,decode,access:(editor,settings)=>editor?local(editor,settings):offline(settings),
        dismiss:editor=>editor?editor.post('preferences',{action:'dismiss'}):offline({hintSeen:true})};
})();
