const I18n=(()=>{
    const tags=['zh-CN','zh-TW','en-US','ja-JP'];
    const names=Messages['language.name'];
    function resolve(pref,list){
        if(Number.isInteger(pref)&&pref>0&&pref<=4)return pref-1;
        for(const value of list){
            if(typeof value!=='string')continue;
            let locale;
            try{locale=new Intl.Locale(value.replaceAll('_','-'));}catch{continue;}
            if(locale.language==='en')return 2;
            if(locale.language==='ja')return 3;
            if(locale.language==='zh')return Number(locale.script==='Hant'||
                (locale.script!=='Hans'&&['TW','HK','MO'].includes(locale.region)));
        }
        return 2;
    }
    let lang=resolve(0,navigator.languages);
    function use(index){lang=index;document.documentElement.lang=tags[lang];}
    function t(key,params={}){
        const row=Object.hasOwn(Messages,key)&&Messages[key];
        if(!row)return 'This message is unavailable.';
        return (row[lang]||row[2]).replace(/\{(\w+)\}/g,(_,k)=>{
            const v=params[k];
            if(k==='count'&&!(Number.isSafeInteger(v)&&v>=0))throw TypeError('count');
            return typeof v==='number'?v.toLocaleString(tags[lang]):String(v);
        });
    }
    function plural(key,count){return t(key+(count===1?'.one':'.other'),{count});}
    const sessions=n=>plural('count.sessions',n);
    const numbers=tags.map(tag=>new Intl.NumberFormat(tag,{maximumFractionDigits:6}));
    // Keep the signed projection in integer microseconds. Only the sub-minute
    // remainder converts to Number, where all six decimal places are safe.
    function duration(value,{sign=false,exact=false}={}){
        if(value==null)return t('ui.Unknown');
        const us=BigInt(value);
        if(!us)return t('ui.0Seconds');
        const prefix=us<0n?'−':sign?'+':'';
        const n=us<0n?-us:us, minute=60000000n;
        const seconds=exact||sign||us<0n||n<minute;
        const minutes=(seconds?n:n+minute/2n)/minute;
        const h=minutes/60n,m=minutes%60n,s=seconds?n%minute:0n;
        const parts=[],format=numbers[lang];
        if(h)parts.push(format.format(h)+t('ui.h'));
        if(m)parts.push(format.format(m)+t('ui.min'));
        if(s)parts.push(format.format(Number(s)/1000000)+t(s===1000000n?'second':'ui.seconds'));
        return prefix+parts.join(' ');
    }
    return {tags,names,resolve,use,t,plural,sessions,duration,get index(){return lang;},get tag(){return tags[lang];}};
})();
const {t,plural}=I18n;

const tr=I18n.t;
I18n.use(I18n.index);
