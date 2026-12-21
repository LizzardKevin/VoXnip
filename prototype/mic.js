export function createMic(onState, onMeter) {
  const devices = navigator.mediaDevices
  let active = null

  async function list() {
    if (!devices?.enumerateDevices) return []
    const inputs = await devices.enumerateDevices().catch(() => [])
    return inputs
      .filter(d => d.kind === 'audioinput' && d.deviceId && !['default', 'communications'].includes(d.deviceId))
      .map(d => ({id: d.deviceId, label: d.label}))
  }

  function meter(session, source) {
    const analyser = session.context.createAnalyser()
    analyser.fftSize = 1024
    source.connect(analyser)
    const samples = new Float32Array(analyser.fftSize)
    let peak = 0
    function tick() {
      analyser.getFloatTimeDomainData(samples)
      let energy = 0
      for (const value of samples) energy += value * value
      const db = 10 * Math.log10(energy / samples.length)
      peak = Math.max(peak * 0.92, Math.min(1, (db + 60) / 60))
      session.frame = requestAnimationFrame(tick)
      onMeter(peak)
    }
    tick()
  }

  function releaseInput(session) {
    clearTimeout(session.timer)
    cancelAnimationFrame(session.frame)
    if (session.recorder?.state === 'recording') session.recorder.stop()
    session.stream?.getTracks().forEach(track => track.stop())
    session.input?.disconnect()
  }

  function dispose() {
    const session = active
    if (!session) return
    active = null
    releaseInput(session)
    session.player?.stop()
    session.context?.close()
  }

  function finish(error = '') {
    dispose()
    onMeter(0)
    onState(error ? 'error' : 'idle', error)
  }

  async function play(session, chunks) {
    if (session !== active) return
    const audio = new Blob(chunks)
    if (!audio.size) return finish('录音太短，请重试')
    try {
      const context = session.context
      const buffer = await context.decodeAudioData(await audio.arrayBuffer())
      if (session !== active) return
      const player = session.player = context.createBufferSource()
      player.buffer = buffer
      player.connect(context.destination)
      player.onended = () => {
        if (session === active) finish()
      }
      player.start()
      meter(session, player)
      onState('playing', '')
    } catch (error) {
      if (session === active) finish(error.name === 'EncodingError' ? '录音太短，请重试' : '无法播放录音')
    }
  }

  function stop() {
    const session = active
    if (!session) return
    if (session.recorder?.state !== 'recording') return finish()
    releaseInput(session)
    onMeter(0)
    onState('waiting', '')
  }

  async function start(deviceId = '') {
    dispose()
    onMeter(0)
    if (!devices?.getUserMedia || !window.MediaRecorder || !window.AudioContext)
      return finish('浏览器不支持录音')
    const session = active = {}
    onState('requesting', '')
    try {
      const context = session.context = new AudioContext()
      await context.resume()
      if (session !== active) return
      const audio = deviceId ? {deviceId: {exact: deviceId}} : true
      const stream = await devices.getUserMedia({audio})
      if (session !== active) {
        stream.getTracks().forEach(track => track.stop())
        return
      }
      session.stream = stream
      const recorder = session.recorder = new MediaRecorder(stream)
      const chunks = []
      recorder.ondataavailable = event => chunks.push(event.data)
      recorder.onerror = stream.getAudioTracks()[0].onended = () => {
        if (session === active) finish('无法使用麦克风')
      }
      recorder.onstop = () => {
        if (session === active) session.timer = setTimeout(() => play(session, chunks), 350)
      }
      session.input = context.createMediaStreamSource(stream)
      recorder.start()
      session.timer = setTimeout(stop, 15000)
      meter(session, session.input)
      onState('recording', '')
    } catch (error) {
      if (session !== active) return
      if (error.name === 'NotAllowedError') return finish('请允许使用麦克风')
      if (['NotFoundError', 'OverconstrainedError'].includes(error.name)) return finish('找不到所选麦克风')
      finish('无法使用麦克风')
    }
  }

  return {list, start, stop, dispose}
}
