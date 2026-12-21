// Android Motion Photo 1.0. The JPEG already contains the completed annotations.
const fs = require('node:fs');
const {join}=require('node:path');
const [, , folder, target] = process.argv;
const read = name => fs.readFileSync(join(folder, name));
const cover = read('still.jpg'), video = read('clip.mp4');
const timeline = JSON.stringify(JSON.parse(read('timeline.json').toString('utf8')))
    .replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;');
if (cover.readUInt16BE(0)!==0xffd8 || cover.readUInt16BE(cover.length-2)!==0xffd9 ||
    video.toString('ascii',4,8)!=='ftyp') throw Error('需要完整的 JPEG 和 MP4');
const xmp=Buffer.from('http://ns.adobe.com/xap/1.0/\0'+
    '<x:xmpmeta xmlns:x="adobe:ns:meta/">'+
    '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'+
    '<rdf:Description rdf:about="" xmlns:Camera="http://ns.google.com/photos/1.0/camera/" '+
    'xmlns:Container="http://ns.google.com/photos/1.0/container/" '+
    'xmlns:Item="http://ns.google.com/photos/1.0/container/item/" '+
    'xmlns:vx="urn:voxnip:motion:1.0" vx:Timeline="'+timeline+'" '+
    'Camera:MotionPhoto="1" Camera:MotionPhotoVersion="1" Camera:MotionPhotoPresentationTimestampUs="2700000">'+
    '<Container:Directory><rdf:Seq>'+
    '<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="image/jpeg" Item:Semantic="Primary" Item:Padding="0"/></rdf:li>'+
    '<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="'+video.length+'"/></rdf:li>'+
    '</rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>','utf8');
const header=Buffer.alloc(4);
header.writeUInt16BE(0xffe1);
header.writeUInt16BE(xmp.length+2,2);
const pos=cover.readUInt16BE(2)===0xffe0 ? 4+cover.readUInt16BE(4) : 2;
const photo=Buffer.concat([cover.subarray(0,pos),header,xmp,cover.subarray(pos),video]);
if (fs.existsSync(target) && !fs.readFileSync(target).equals(photo))
    throw Error('同名文件已存在且内容不同，请先确认保存位置。');
if (!fs.existsSync(target)) fs.writeFileSync(target,photo,{flag:'wx'});
console.log(target,photo.length,'bytes');
