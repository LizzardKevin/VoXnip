import React,{useRef,useState} from 'react'
import {I,useHub} from './settings'

// A path typed or imported as text cannot authorize a directory. Keep the
// browser handle out of the serializable preferences and scoped to this page.
let directory=null
export function resetFolder(){directory=null}
export function selectedFolder(){return directory}

export function Folder({label,value,change}){
 const {t,say}=useHub()
 const field=useRef()
 const [editing,edit]=useState(false)
 const browse=t('选择文件夹')
 async function select(){
  if(!window.showDirectoryPicker)return say(t('请用 Edge 或 Chrome 打开原型来选择文件夹'))
  try{
   const picked=await window.showDirectoryPicker({
    id:'voxnip-captures',mode:'readwrite',startIn:directory||'pictures'
   })
   if(!field.current)return
   directory=picked
   change(picked.name)
   edit(false)
  }catch(e){
   if(e.name!=='AbortError')say(t('无法使用这个文件夹，请重新选择'))
  }
 }
 return <div className="folder-field">
  <div className="path-editor" data-editing={editing}>
   <button type="button" id="choose-output-dir" title={browse} aria-label={browse} onClick={select}><I name="FolderOpen" size={18}/></button>
   <input ref={field} type="text" aria-label={label} value={value} readOnly={!editing}
    placeholder={t('浏览器下载目录')} title={editing?value:browse}
    onClick={()=>{if(!editing)select()}}
    onBlur={()=>edit(false)}
    onChange={e=>{resetFolder();change(e.target.value)}}
    onKeyDown={e=>{
     if(e.key==='Enter'||(!editing&&e.key===' ')){e.preventDefault();select()}
     if(editing&&e.key==='Escape'){e.stopPropagation();edit(false)}
    }} maxLength={260}/>
   <button type="button" aria-label={t('编辑路径')} title={t('编辑路径')}
    onClick={()=>{edit(true);field.current.focus();field.current.select()}}><I name="Pencil" size={15}/></button>
  </div>
  {value&&!directory&&<small>{t('请点击文件夹图标确认手填路径')}</small>}
 </div>
}

export async function saveInFolder(dir,name,blob){
 // The filename has one-second precision. Never truncate an earlier capture.
 const split=name.lastIndexOf('.')
 for(let n=0;;n++){
  const candidate=n?name.slice(0,split)+' ('+n+')'+name.slice(split):name
  try{await dir.getFileHandle(candidate);continue}
  catch(e){if(e.name!=='NotFoundError')throw e}
  const file=await dir.getFileHandle(candidate,{create:true})
  const stream=await file.createWritable()
  await stream.write(blob)
  await stream.close()
  return candidate
 }
}
