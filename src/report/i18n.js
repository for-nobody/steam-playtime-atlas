const I18n=(()=>{
    const tags=['zh-CN','zh-TW','en-US','ja-JP'];
    const names=['简体中文','繁體中文','English','日本語'];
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
    return {tags,names,resolve,use,t,plural,get index(){return lang;},get tag(){return tags[lang];}};
})();
const {t,plural}=I18n;

const tr=I18n.t;
I18n.use(I18n.index);
