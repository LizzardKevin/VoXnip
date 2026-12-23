// One catalog drives navigation, search, defaults and the section reset.
const row=(id,label,icon,value,kind,hint='',opts=[])=>({id,label,icon,value,kind,hint,opts})
const on=(id,label,ic,value=true,hint='')=>row(id,label,ic,value,'switch',hint)
const pick=(id,label,ic,opts,value=opts[0],hint='')=>row(id,label,ic,value,'pick',hint,opts)
const menu=(id,label,ic,opts,value=opts[0],hint='')=>row(id,label,ic,value,'menu',hint,opts)
const range=(id,label,ic,value,min,max,unit='%')=>row(id,label,ic,value,'range','',[min,max,unit])
const key=(id,label,value,icon='Keyboard')=>row(id,label,icon,value,'key')
const group=(title,...rows)=>({title,rows})
const tab=(name,icon,...groups)=>({name,icon,groups})
const entry=(id,label,icon,kind,hint='')=>row(id,label,icon,'',kind,hint)
export const catalog=[
 tab('常规与外观','SlidersHorizontal',
  group('启动与运行',
   on('boot','登录后自动启动','start',false,'登录 Windows 后在后台运行'),
   on('resident','关闭窗口后驻留托盘','tray',true,'关闭设置中心后仍可使用截图快捷键'),
   on('trayIcon','显示托盘图标','PanelBottom')),
  group('界面外观',
   pick('theme','明暗模式','theme',['跟随系统','浅色','深色'],'深色'),
   entry('brand','主题','Palette','themes','配色参考'),
   pick('material','界面材质','glass',['自动','液态玻璃','纯色'],'自动'),
   pick('size','界面尺寸','CaseSensitive',['紧凑','宽松']),
   entry('language','显示语言','Languages','language'),
   on('motion','界面动效','Waves',true,'关闭后减少控件过渡和弹性效果')),
  group('通知',on('noticeCopy','复制成功提示','Copy'),on('noticeSave','保存成功提示','Save'),on('noticeError','错误通知','Bell'))),
 tab('快捷键与系统接管','Keyboard',
  group('系统截图键',on('print','Print Screen','Keyboard',true,'截图工具运行时使用系统截图键'),on('winS','Win + Shift + S','Monitor',true,'仅预览接管状态，不拦截系统操作')),
  group('截图快捷键',key('shortcut','截图','Alt + A'),entry('additional','添加截图快捷键','Plus','additional','最多添加两个组合键')),
  group('鼠标操作',...['中键','前进键','后退键'].map((k,i)=>menu('mouse'+i,k,'Mouse',['不分配','截图','贴图','按住说话','文字识别']))),
  group('标注快捷键',entry('toolkeys','工具按键','Pencil','toolkeys','点击按键即可修改'))),
 tab('截图与贴图','ScanLine',
  group('截图',pick('captureMode','截图模式','crop',['自由框选','窗口','全屏']),menu('snap','智能吸附','Crosshair',['窗口和控件','仅窗口','关']),on('freeze','冻结桌面','Pause'),on('cursor','包含鼠标指针','MousePointer2',false),on('repeat','记住上次选区','History',false)),
  group('选区与辅助信息',range('edge','边框粗细','Square',2,1,5,' px'),pick('handles','控制点形状','Focus',['方形','圆形']),range('shade','选区外暗度','Moon',56,15,85),on('showMeasure','显示选区尺寸','ScanLine'),on('coordinate','显示坐标','Crosshair',false),on('magnifier','显示放大镜','ZoomIn'),on('pipette','启用取色器','Pipette')),
  group('完成与取消',on('fullDouble','双击左键截取全屏','Expand',true,'自由框选时，未选区域直接双击即可复制全屏'),on('dbl','双击选区复制','MousePointerClick'),menu('rightClick','单击右键','Mouse',['取消截图','撤销上一步']),menu('escape','按下 Esc','Keyboard',['取消截图','退出当前工具'])),
  group('长截图',entry('longLink','长截图','ScrollText','pluginLink')),
  group('桌面贴图',on('pinTop','默认置顶','Pin'),on('passthrough','鼠标穿透','pass',false,'点击贴图时，操作下方的窗口'),on('pinClose','双击关闭贴图','X'),on('pinZoom','滚轮缩放','ZoomIn'),range('pinAlpha','贴图不透明度','Layers',100,30,100),on('pinOutline','显示边框','Square'),on('pinShadow','显示阴影','Layers'),range('pinRadius','贴图圆角','SquareRoundCorner',10,0,28,' px'))),
 tab('标注与工具栏','PencilRuler',
  group('工具栏',entry('order','工具顺序与可见性','GripVertical','order','拖动排序，点击眼睛隐藏或显示工具'),on('compact','收起次要工具','Ellipsis',false,'把椭圆、荧光笔、橡皮擦放入更多'),menu('barPlace','工具栏位置','PanelBottom',['自动避让','优先在下方','优先在上方']),on('tips','显示工具名称与快捷键','Info'),on('hints','显示操作提示','CircleHelp')),
  group('图形与画笔',entry('pens','默认标注颜色','Palette','pens','双击色块可修改颜色'),range('thick','线条粗细','arrow',8,1,16,' px'),pick('lineStyle','线型','Pencil',['实线','虚线']),on('rounded','圆角矩形','SquareRoundCorner',false),on('filled','图形填充','PaintBucket',false),menu('arrowHead','箭头样式','ArrowUpRight',['实心','线形','双向','虚线']),range('highAlpha','荧光笔不透明度','Highlighter',42,10,100),pick('smooth','笔迹平滑','Waves',['关','较弱','较强'],'较弱')),
  group('文字与序号',row('font','字体','Type','微软雅黑','font'),range('typeSize','默认字号','CaseSensitive',32,14,64,' px'),on('bold','粗体','Bold'),on('stroke','文字描边','Type',false),on('textBackground','文字背景','Square',false),pick('series','序号样式','Hash',['数字','字母']),on('increase','自动递增','Plus')),
  group('隐私遮挡',pick('mask','默认遮挡方式','Grid2X2',['马赛克','模糊','纯色遮盖']),range('maskSize','遮挡强度','Grid2X2',16,6,32,' px')),
  group('编辑习惯',on('lastTool','记住上次工具','History',false),on('keepStyle','记住工具样式','Palette'))),
 tab('复制、保存与历史','Copy',
  group('复制与粘贴',on('autoCopy','完成截图后复制','Copy'),pick('copyType','复制为','Clipboard',['图片','文件']),on('autoPaste','智能粘贴','paste',true,'光标在原输入框时尝试粘贴，失败时保留剪贴板'),menu('pasteContent','粘贴内容','Clipboard',['按目标自动选择','仅图片','图片和文字'])),
  group('图片保存',on('autoSave','完成时自动保存','FolderOpen',false),entry('folder','保存位置','FolderOpen','folder'),pick('format','图片格式','FileImage',['PNG','JPEG','WebP']),range('quality','压缩质量','Image',95,10,100),row('prefix','文件名前缀','FileText','截语','text'),entry('name','文件名预览','Calendar','name')),
  group('截图历史',on('history','保存截图历史','History',false),menu('retention','保留期限','Clock',['7 天','30 天','90 天','不自动删除']),range('historyCount','最多保存','Layers',50,10,200,' 张'))),
 tab('语音与识别','AudioLines',
  group('语音输入',entry('mic','麦克风','wave','mic','仅在本机录音，停止后自动回放'),pick('mode','录音方式','Mic',['点击开始与结束','按住说话']),on('endSilence','静音时自动结束','Timer',false)),
  group('识别插件',entry('speechLink','语音转写','AudioLines','pluginLink'),entry('ocrLink','文字识别','ScanText','pluginLink'),entry('qrLink','二维码识别','QrCode','pluginLink')),
  group('专业词典',entry('words','批量导入词汇','BookOpen','words'))),
 tab('插件','Puzzle',group('插件管理',entry('store','插件中心','Plug','plugins'))),
 tab('实况与分享','CirclePlay',
  group('实况截图',on('live','启用实况截图','Camera',false),on('timeline','记录标注过程','Pencil'),pick('cover','静态封面','crop',['最终标注','原始画面']),pick('speed','回放速度','Play',['0.5×','1×','1.5×','2×'],'1×'),range('linger','结尾停留','Clock',1,0,5,' 秒'),on('trace','逐笔播放','Waves')),
  group('声音',on('originalAudio','附带讲解原声','wave',false,'默认只分享标注和文字'),menu('audioQuality','声音质量','Volume2',['标准','高质量']),on('sync','语音与标注同步','Link2')),
  group('格式与分享',menu('liveFormat','输出格式','FileImage',['Motion Photo','Apple Live Photo','MP4'],'Motion Photo','微信能否识别实况取决于设备与发送方式'),on('smartFormat','按目标应用选择格式','Share2'),on('attachText','包含转写文字','FileText'),on('attachCoords','包含标注坐标','Crosshair'),on('attachTimeline','包含时间轴','Timer'))),
 tab('关于','Info',
  group('截语 · VoXnip',entry('build','版本','Info','version'),entry('conf','导入与导出设置','FileJson','config'),entry('test','诊断信息','Monitor','diagnosis'),entry('license','开源组件与许可','BookOpen','license'),entry('policy','隐私说明','ShieldCheck','policy'),entry('feedback','意见反馈','MessageSquareText','feedback'),entry('resetAll','恢复全部默认设置','RotateCcw','resetAll')))
]

export const packages=[
 {id:'speech',name:'语音转写',icon:'AudioLines',desc:'将语音转成文字，支持本地识别',groups:[
  group('本地转写',on('useVoice','显示语音入口','wave'),menu('asr','语音模型','CloudOff',['SenseVoice Small','Whisper Base']),menu('asrLang','识别语言','Languages',['自动识别','普通话','粤语','英语','日语','韩语']),on('punct','自动标点','Type'),on('digits','使用阿拉伯数字','Hash'),on('spaces','中英文间自动加空格','TextCursorInput')),
  group('模型管理',on('lazy','按需加载','HardDrive'),menu('unload','空闲后释放','Clock',['3 分钟','10 分钟','30 分钟']))]},
 {id:'ocr',name:'文字识别',icon:'ScanText',desc:'提取截图中的文字，保留段落与换行',groups:[
  group('识别图片',menu('ocr','文字识别引擎','ScanText',['系统识别','本地离线模型']),menu('ocrLanguage','文字语言','Languages',['自动识别','简体中文','英语']),on('linebreak','保留段落换行','TextCursorInput'))]},
 {id:'qr',name:'二维码识别',icon:'QrCode',desc:'检测选区中的二维码，提取内容',groups:[
  group('二维码识别',on('qr','自动识别二维码','QrCode'),on('copyQR','复制二维码识别结果','Copy',false))]},
 {id:'long',name:'长截图',icon:'ScrollText',desc:'滚动页面并拼接为一张长图',groups:[
  group('长截图',pick('scroll','滚动方式','ScrollText',['自动','手动']),pick('direction','拼接方向','ArrowUpDown',['纵向','横向']))]},
 {id:'ai',name:'AI 协作',icon:'Sparkles',desc:'把标注、语音和文字交给智能体',groups:[
  group('智能体集成',...['Claude Code','Codex','WorkBuddy','Antigravity'].map((a,i)=>entry('agent'+i,a,'Plug','agent'))),
  group('输入内容',pick('compose','组合方式','paste',['图文一起','仅图片','仅文字']),on('relate','关联语音与标注','Link2'),menu('rewrite','指令整理','WandSparkles',['保留原话','整理口语','结构化要求']),on('coords','附带选区坐标','Crosshair'),on('windowName','附带窗口名称','PanelTop',false),on('ocrText','附带识别文字','ScanText',false)),
  group('模型与隐私',on('local','只在本地处理','ShieldCheck',true,'关闭后可预览外部模型设置，不会上传内容'),menu('aiModel','处理模型','Package',['本地模型','外部模型']),on('authorize','外部传输前确认','LockKeyhole'))]}
]
import themes from './themes.json'
export {themes}
// Keys are persisted preferences shared with the native editor.
export const themeKeywords=[...Object.keys(themes),'微信']
// Bright detail stroke and a separate, deeper text color for light surfaces.
export const lightInk={
 ChatGPT:['#006fdf','#004b9a'], Claude:['#df440d','#942e05'],
 Gemini:['#7440ed','#5122ad'], WorkBuddy:['#009a7e','#005e50'],
 GitHub:['#191e25','#171c24'], WeChat:['#008f35','#005e25']
}
export const rows=[...catalog,...packages].flatMap(p=>p.groups.flatMap(g=>g.rows))
export const initial=Object.fromEntries(rows.filter(o=>o.value!=='').map(o=>[o.id,o.value]))
export const order=['move','rect','ellipse','arrow','pen','high','text','count','blur','erase']
Object.assign(initial,{folder:'',language:'auto',brand:'WeChat',pens:[null,'#f86c6c','#71a6f9','#f8d45f','#55c99f','#f7a257'],ink:0,words:[],additional:[],order,invisible:[],toolkeys:{move:'V',rect:'R',ellipse:'O',arrow:'A',pen:'P',high:'H',text:'T',count:'N',blur:'M',erase:'E',voice:'G'}})
export const colorsOf=v=>v.pens.map(c=>c||themes[v.brand])
