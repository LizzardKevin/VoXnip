import React,{useEffect,useState,useRef} from 'react'
import {createMic} from './mic'
import {I,useHub} from './settings'
let chosenDevice=''
export function Microphone(){
 const {t}=useHub()
 const [devices,setDevices]=useState([]),[id,setId]=useState(chosenDevice)
 const [phase,status]=useState('idle'),[error,fail]=useState('')
 const mic=useRef(),level=useRef()
 useEffect(()=>{
  let alive=true
  async function list(){
   const options=await mic.current.list().catch(()=>[])
   if(!alive)return
   setDevices(options)
   if(!options.some(d=>d.id===chosenDevice)){chosenDevice='';setId('')}
  }
  mic.current=createMic((p,e)=>{
   if(!alive)return
   status(p);fail(e)
   if(p==='recording')list()
  },v=>{
   if(level.current){
    const bars=level.current.children
    for(let i=0;i<bars.length;i++)bars[i].classList.toggle('lit',i<Math.round(v*bars.length))
    level.current.setAttribute('aria-valuenow',String(Math.round(v*100)))
   }
  })
  list()
  const leave=()=>{
   if(!document.hidden)return
   mic.current.dispose()
   status('idle');fail('')
   level.current?.querySelectorAll('i').forEach(bar=>bar.classList.remove('lit'))
   level.current?.setAttribute('aria-valuenow','0')
  }
  document.addEventListener('visibilitychange',leave)
  navigator.mediaDevices?.addEventListener('devicechange',list)
  return ()=>{alive=false;document.removeEventListener('visibilitychange',leave);mic.current.dispose();navigator.mediaDevices?.removeEventListener('devicechange',list)}
 },[])
 const busy=!['idle','error'].includes(phase)
 const info=t(({recording:'停止录音',waiting:'等待回放',playing:'正在回放',requesting:'正在申请权限'})[phase]||'点击测试麦克风')
 return <div className="micbox" data-phase={phase}>
  <div>
   <div className="menu-select"><select aria-label={t('麦克风')} value={id} onChange={e=>{mic.current.stop();chosenDevice=e.target.value;setId(chosenDevice)}} disabled={busy}>
   <option value="">{t('系统默认设备')}</option>
   {devices.map((d,i)=><option key={d.id} value={d.id}>{d.label||t('麦克风')+' '+(i+1)}</option>)}
   </select><I name="ChevronDown" size={16}/></div>
   <button data-mic-test aria-label={info} title={info} className={'micbutton '+(busy?'active':'')} onClick={()=>busy?mic.current.stop():mic.current.start(id)}><i/></button>
  </div>
  <div className="meter" ref={level} role="meter" aria-label={t('输入音量')} aria-valuemin="0" aria-valuemax="100" aria-valuenow="0">{Array.from({length:30},(_,i)=><i key={i}/>)}</div>
  {(error||busy)&&<small role="status">{t(error)||info}</small>}
 </div>
}
const prompts={
 zh:'请根据当前项目的名称、代码、文档和常用的中英文技术词，整理一份语音识别专业词典。保留专名的准确拼写和大小写，去重，排除密码、密钥和个人信息。请直接生成 UTF-8 的 terms.md 或 terms.txt 文件，每行一个词或短语，不加编号、解释、标题或代码围栏。',
 en:'Create a UTF-8 terms.md or terms.txt speech recognition glossary from this project. Include project names, APIs and common technical terms. Preserve exact spelling and case. Remove duplicates, personal information and secrets. Write one word or phrase per line, without headings, numbering, comments or code fences.',
 fr:'Crée un lexique de reconnaissance vocale à partir de ce projet, de son code et de ses documents. Conserve les noms et termes techniques avec leur casse exacte. Exclus les doublons, données personnelles et secrets. Génère terms.md ou terms.txt en UTF-8, une expression par ligne, sans titre, liste, explication ni bloc de code.',
 ja:'このプロジェクトの名称、コード、文書から音声認識用の専門用語集を作ってください。固有名詞や技術用語は大文字・小文字を正確に残し、重複、秘密情報、個人情報を除外してください。UTF-8 の terms.md または terms.txt を作成し、1 行に 1 語または 1 フレーズだけを記載してください。見出し、番号、解説、コードブロックは不要です。',
 es:'Crea un glosario de reconocimiento de voz basado en este proyecto, su código y su documentación. Conserva la ortografía y las mayúsculas de nombres y términos técnicos. Elimina duplicados, secretos y datos personales. Genera terms.md o terms.txt en UTF-8, un término por línea, sin títulos, numeración, explicaciones ni bloques de código.',
 ko:'이 프로젝트의 이름, 코드와 문서를 바탕으로 음성 인식용 전문 용어집을 만들어 주세요. 고유 명사와 기술 용어의 철자와 대소문자는 유지하고 중복, 비밀 정보와 개인 정보는 제외하세요. UTF-8 형식의 terms.md 또는 terms.txt 파일을 만들고 줄마다 한 단어나 구문만 작성하세요. 제목, 번호, 설명, 코드 블록을 넣지 마세요.'
}
export function Dictionary({value,change}){
 const {say,t,code}=useHub(),field=useRef(),file=useRef()
 const [over,drag]=useState(false),[expanded,expand]=useState(false)
 async function importWords(files){
  drag(false)
  if(!files?.length)return
  const next=new Map(value.map(w=>[w.toLowerCase(),w]))
  try{
   for(const f of files){
    if(!/\.(md|txt)$/i.test(f.name)||f.size>1024*1024)throw Error()
    for(const l of (await f.text()).split(/\r?\n/)){
     const w=l.trim().replace(/^(?:[-*+]\s+|\d+[.)、]\s*)/,'').replace(/^\*\*(.+)\*\*$/,'$1').trim()
     if(w&&w.length<=100&&!/^(#|```|~~~)/.test(w)&&!next.has(w.toLowerCase()))next.set(w.toLowerCase(),w)
    }
   }
   if(next.size>5000)throw Error()
   change([...next.values()]);say(t('已导入')+' '+(next.size-value.length)+' '+t('个词'))
  }catch{say(t('请使用有效的 .md 或 .txt 词典文件'))}
 }
 return <div className="dict">
  <textarea aria-label={t('专业词典')} ref={field} readOnly rows="3" value={prompts[code]}/>
  <button className="quiet" onClick={async()=>{try{await navigator.clipboard.writeText(prompts[code]);say(t('提示词已复制'))}catch{field.current.select()}}}><I name="Copy" size={16}/>{t('复制提示词')}</button>
  <input ref={file} hidden type="file" accept=".md,.txt" multiple onChange={e=>{importWords(Array.from(e.target.files));e.target.value=''}}/>
  <button className={'dropzone '+(over?'over':'')} onDragOver={e=>{e.preventDefault();drag(true)}} onDragLeave={()=>drag(false)}
   onDrop={e=>{e.preventDefault();e.stopPropagation();importWords(e.dataTransfer.files)}} onClick={()=>file.current.click()}>
   <I name="FileDown" size={24}/><span>{t('拖入 .md 或 .txt 文件')}<small>{t('每行一个词，自动去重')}</small></span><b>{t('选择文件')}</b>
  </button>
  <div className="chips">{value.slice(0,expanded?value.length:12).map(v=><button key={v} title={t('移除')+' '+v} onClick={()=>change(value.filter(s=>s!==v))}>{v}<I name="X" size={14}/></button>)}
  {value.length>12&&<button onClick={()=>expand(!expanded)}>{expanded?'−':'+'+(value.length-12)}</button>}</div>
 </div>
}
const installedFonts=new Map()
export function Fonts({value,change}){
 const {t,say}=useHub(),file=useRef()
 const [list,fill]=useState([]),[open,toggle]=useState(false),[query,search]=useState('')
 const fonts=[...new Set(['微软雅黑','等线','楷体',...installedFonts.keys(),value])]
 function choose(font){installedFonts.set(font,true);change(font);toggle(false)}
 async function load(){
  if(open)return toggle(false)
  toggle(true);search('')
  if(!window.queryLocalFonts)return
  try{
   const all=await window.queryLocalFonts()
   fill([...new Set(all.map(f=>f.family))].sort())
  }catch{say(t('可以从文件添加字体'))}
 }
 async function addFile(f){
  if(!f)return
  try{
   const family=f.name.replace(/\.[^.]+$/,'').replace(/[^ \p{L}\p{N}_-]/gu,'').trim()
   if(!family||f.size>50e6)throw Error()
   const face=new FontFace(family,await f.arrayBuffer())
   document.fonts.add(await face.load());choose(family)
  }catch{say(t('无法加载字体'))}
 }
 return <div className="fontkit">
  <div className="menu-select"><select aria-label={t('字体')} value={value} onChange={e=>change(e.target.value)}>{fonts.map(f=><option key={f} value={f}>{f}</option>)}</select><I name="ChevronDown" size={14}/></div>
  <button className="quiet" aria-label={t('添加系统字体')} title={t('添加系统字体')} onClick={load}><I name="Plus" size={18}/></button>
  {open&&<div className="fontlist">
   <input autoFocus placeholder={t('搜索字体')} value={query} onChange={e=>search(e.target.value)}/>
   <div>{list.filter(f=>f.toLowerCase().includes(query.toLowerCase())).map(f=><button key={f} style={{fontFamily:f}} onClick={()=>choose(f)}>{f}</button>)}</div>
   <input type="file" ref={file} hidden accept=".ttf,.otf,.woff,.woff2" onChange={e=>addFile(e.target.files[0])}/>
   <button className="quiet" onClick={()=>file.current.click()}>{t('导入字体文件')}</button>
  </div>}
 </div>
}
