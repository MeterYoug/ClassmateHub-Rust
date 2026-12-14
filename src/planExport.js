const fontFamily = '"Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", sans-serif'
const CELL_WIDTH = 136
const CELL_HEIGHT = 82
const ROW_HEADER_WIDTH = 64
const COL_HEADER_HEIGHT = 42
const PODIUM_BAR_HEIGHT = 40
const PODIUM_SIDE_WIDTH = 52
const MARGIN_X = 36
const MARGIN_Y = 28
const TITLE_HEIGHT = 48
const PODIUM_GAP = 14
const MAX_CANVAS_PIXELS = 36_000_000
const MAX_CANVAS_EDGE = 16_384

function wrapLines(context, text, maxWidth, limit) {
  const result = ['']
  for (const char of String(text)) {
    const last = result.length - 1
    if (!result[last] || (char !== '\n' && context.measureText(result[last] + char).width <= maxWidth)) {
      if (char !== '\n') result[last] += char
    } else {
      if (result.length === limit) {
        while (result[last] && context.measureText(result[last] + '…').width > maxWidth) {
          result[last] = result[last].slice(0, -1)
        }
        result[last] += '…'
        break
      }
      result.push(char === '\n' ? '' : char)
    }
  }
  return result
}

function drawCenteredText(context, value, centerX, centerY, maxWidth, size, options = {}) {
  const { weight = 'normal', color = '#111111', limit = 1, lineGap = 4 } = options
  context.font = `${weight} ${size}px ${fontFamily}`
  context.fillStyle = color
  context.textAlign = 'center'
  context.textBaseline = 'middle'
  const lines = wrapLines(context, value, maxWidth, limit)
  const step = size + lineGap
  const startY = centerY - ((lines.length - 1) * step) / 2
  lines.forEach((line, index) => {
    context.fillText(line, centerX, startY + index * step)
  })
}

function createCanvas(logicalWidth, logicalHeight, preferredScale = 2) {
  let scale = preferredScale
  while (
    scale > 1 &&
    (logicalWidth * scale > MAX_CANVAS_EDGE ||
      logicalHeight * scale > MAX_CANVAS_EDGE ||
      logicalWidth * logicalHeight * scale * scale > MAX_CANVAS_PIXELS)
  ) {
    scale = Math.max(1, scale - 0.5)
  }
  const pixelWidth = Math.ceil(logicalWidth * scale)
  const pixelHeight = Math.ceil(logicalHeight * scale)
  if (pixelWidth * pixelHeight > 40_000_000 || pixelWidth > MAX_CANVAS_EDGE || pixelHeight > MAX_CANVAS_EDGE) {
    throw new Error('座位表尺寸超出图像导出范围，请使用 Excel 导出')
  }
  const canvas = document.createElement('canvas')
  canvas.width = pixelWidth
  canvas.height = pixelHeight
  const context = canvas.getContext('2d')
  if (!context) throw new Error('无法创建图像')
  context.fillStyle = '#ffffff'
  context.fillRect(0, 0, pixelWidth, pixelHeight)
  if (typeof context.scale === 'function') {
    context.scale(scale, scale)
  }
  return { canvas, context }
}

function strokeBox(context, x, y, width, height, lineWidth = 1, color = '#333333') {
  context.strokeStyle = color
  context.lineWidth = lineWidth
  context.strokeRect(x, y, width, height)
}

function drawSheet(sheet, cells) {
  const rows = sheet.rows
  const columns = sheet.columns
  const podium = sheet.podium || (sheet.podium_front ? 'front' : 'back')
  const podiumSide = podium === 'left' || podium === 'right'
  const seatCoordinate = (index, size) => (sheet.teacher ? size - index + 1 : index)

  const tableWidth = ROW_HEADER_WIDTH + columns * CELL_WIDTH
  const tableHeight = COL_HEADER_HEIGHT + rows * CELL_HEIGHT
  const sideSpace = podiumSide ? PODIUM_SIDE_WIDTH + PODIUM_GAP : 0
  const topPodiumSpace = podium === 'front' ? PODIUM_BAR_HEIGHT + PODIUM_GAP : 0
  const bottomPodiumSpace = podium === 'back' ? PODIUM_BAR_HEIGHT + PODIUM_GAP : 0

  const logicalWidth = Math.max(tableWidth + sideSpace + MARGIN_X * 2, 520)
  const logicalHeight = MARGIN_Y * 2 + TITLE_HEIGHT + topPodiumSpace + tableHeight + bottomPodiumSpace
  const { canvas, context } = createCanvas(logicalWidth, logicalHeight, 2)

  const contentWidth = tableWidth + sideSpace
  const contentLeft = Math.floor((logicalWidth - contentWidth) / 2)
  const tableLeft = contentLeft + (podium === 'left' ? sideSpace : 0)
  const tableTop = MARGIN_Y + TITLE_HEIGHT + topPodiumSpace
  const seatGridLeft = tableLeft + ROW_HEADER_WIDTH
  const seatGridTop = tableTop + COL_HEADER_HEIGHT
  const seatGridWidth = columns * CELL_WIDTH
  const seatGridHeight = rows * CELL_HEIGHT

  // 顶部标题（纯黑白打印风格，无底色、无视角副标题）
  const titleText = `${sheet.class_name} 座位表`
  drawCenteredText(context, titleText, logicalWidth / 2, MARGIN_Y + 20, logicalWidth - MARGIN_X * 2, 28, {
    weight: 'bold',
    color: '#111111',
  })

  // 讲台（纯白底 + 清晰深色边框，支持四向讲台与 180° 视角翻转）
  if (podiumSide) {
    const podiumX = podium === 'left' ? contentLeft : tableLeft + tableWidth + PODIUM_GAP
    strokeBox(context, podiumX, seatGridTop, PODIUM_SIDE_WIDTH, seatGridHeight, 1.8, '#222222')
    drawCenteredText(context, '讲\n台', podiumX + PODIUM_SIDE_WIDTH / 2, seatGridTop + seatGridHeight / 2, PODIUM_SIDE_WIDTH - 8, 18, {
      weight: 'bold',
      color: '#111111',
      limit: 2,
      lineGap: 14,
    })
  } else {
    const podiumY = podium === 'front' ? tableTop - PODIUM_GAP - PODIUM_BAR_HEIGHT : tableTop + tableHeight + PODIUM_GAP
    strokeBox(context, seatGridLeft, podiumY, seatGridWidth, PODIUM_BAR_HEIGHT, 1.8, '#222222')
    drawCenteredText(
      context,
      '讲台',
      seatGridLeft + seatGridWidth / 2,
      podiumY + PODIUM_BAR_HEIGHT / 2,
      seatGridWidth - 24,
      18,
      { weight: 'bold', color: '#111111' },
    )
  }

  // 左上角表头：排 / 列
  strokeBox(context, tableLeft, tableTop, ROW_HEADER_WIDTH, COL_HEADER_HEIGHT, 1, '#333333')
  drawCenteredText(context, '排 \\ 列', tableLeft + ROW_HEADER_WIDTH / 2, tableTop + COL_HEADER_HEIGHT / 2, ROW_HEADER_WIDTH - 8, 14, {
    weight: 'bold',
    color: '#222222',
  })

  // 顶部列号表头（显示原始列号数字）
  for (let dx = 0; dx < columns; dx++) {
    const column = seatCoordinate(dx + 1, columns)
    const x = seatGridLeft + dx * CELL_WIDTH
    strokeBox(context, x, tableTop, CELL_WIDTH, COL_HEADER_HEIGHT, 1, '#333333')
    drawCenteredText(context, String(column), x + CELL_WIDTH / 2, tableTop + COL_HEADER_HEIGHT / 2, CELL_WIDTH - 12, 16, {
      weight: 'bold',
      color: '#111111',
    })
  }

  // 左侧排号表头 + 座位单元格（纯白底、清晰黑框、姓名居中）
  for (let dy = 0; dy < rows; dy++) {
    const row = seatCoordinate(dy + 1, rows)
    const y = seatGridTop + dy * CELL_HEIGHT

    strokeBox(context, tableLeft, y, ROW_HEADER_WIDTH, CELL_HEIGHT, 1, '#333333')
    drawCenteredText(context, String(row), tableLeft + ROW_HEADER_WIDTH / 2, y + CELL_HEIGHT / 2, ROW_HEADER_WIDTH - 8, 16, {
      weight: 'bold',
      color: '#111111',
    })

    for (let dx = 0; dx < columns; dx++) {
      const column = seatCoordinate(dx + 1, columns)
      const x = seatGridLeft + dx * CELL_WIDTH
      strokeBox(context, x, y, CELL_WIDTH, CELL_HEIGHT, 1, '#333333')

      const item = cells.get(`${row}:${column}`)
      if (!item) continue

      const centerX = x + CELL_WIDTH / 2
      const centerY = y + CELL_HEIGHT / 2
      const innerWidth = CELL_WIDTH - 16

      if (item.kind !== 'seat') {
        drawCenteredText(context, item.kind === 'aisle' ? '过道' : '不可用', centerX, centerY, innerWidth, 16, {
          color: '#666666',
        })
        continue
      }

      if (!item.name) {
        drawCenteredText(context, '空座', centerX, centerY, innerWidth, 15, {
          color: '#777777',
        })
        continue
      }

      if (item.number != null) {
        const subText = item.number + (item.locked ? ' · 锁' : '')
        drawCenteredText(context, item.name, centerX, centerY - 11, innerWidth, 20, {
          weight: 'bold',
          color: '#111111',
          limit: 2,
          lineGap: 2,
        })
        drawCenteredText(context, subText, centerX, centerY + 18, innerWidth, 12, {
          color: '#444444',
        })
      } else {
        drawCenteredText(context, item.name, centerX, centerY, innerWidth, 22, {
          weight: 'bold',
          color: '#111111',
          limit: 2,
          lineGap: 3,
        })
      }
    }
  }

  // 整张表格加粗外框，打印更有层次
  strokeBox(context, tableLeft, tableTop, tableWidth, tableHeight, 2, '#222222')

  return { canvas, logicalWidth, logicalHeight }
}

function encodePng(canvas) {
  return new Promise((resolve, reject) =>
    canvas.toBlob(blob => {
      if (blob) resolve(blob.arrayBuffer())
      else reject(new Error('无法生成 PNG'))
    }, 'image/png'),
  )
}

export async function renderPlan(sheet, format) {
  await document.fonts.ready
  const cells = new Map(sheet.cells.map(cell => [`${cell.row}:${cell.column}`, cell]))
  const { canvas, logicalWidth, logicalHeight } = drawSheet(sheet, cells)

  if (format === 'png') return encodePng(canvas)

  const { jsPDF } = await import('jspdf')
  const pageWidth = 297
  const pageHeight = 210
  const margin = 10
  const pdf = new jsPDF({ orientation: 'landscape', unit: 'mm', format: 'a4', compress: true })

  const maxW = pageWidth - margin * 2
  const maxH = pageHeight - margin * 2
  const scale = Math.min(maxW / logicalWidth, maxH / logicalHeight)
  const renderW = logicalWidth * scale
  const renderH = logicalHeight * scale
  const offsetX = (pageWidth - renderW) / 2
  const offsetY = (pageHeight - renderH) / 2

  pdf.addImage(canvas.toDataURL('image/png'), 'PNG', offsetX, offsetY, renderW, renderH)
  return pdf.output('arraybuffer')
}
const oppositePodium = { front: 'back', back: 'front', left: 'right', right: 'left' }
const EXAM_CELL_WIDTH = 128
const EXAM_LABEL_SIZE = 16

function examDimensions(rows, columns, podium) {
  const side = podium === 'left' || podium === 'right'
  return {
    width: MARGIN_X * 2 + ROW_HEADER_WIDTH + columns * EXAM_CELL_WIDTH + (side ? 120 : 0),
    height: MARGIN_Y * 2 + TITLE_HEIGHT + COL_HEADER_HEIGHT + rows * CELL_HEIGHT + (side ? 0 : 54),
  }
}

function drawExamPage(sheet, labels, rows, columns, cells, podium, page, total) {
  const { width, height } = examDimensions(rows.length, columns.length, podium)
  let canvas, context
  try {
    ({ canvas, context } = createCanvas(width, height))
  } catch {
    throw new Error(labels.imageTooLarge)
  }

  const left = MARGIN_X + (podium === 'left' ? 120 : 0)
  const top = MARGIN_Y + TITLE_HEIGHT + (podium === 'front' ? 54 : 0)
  const gridX = left + ROW_HEADER_WIDTH
  const gridY = top + COL_HEADER_HEIGHT
  const gridWidth = columns.length * EXAM_CELL_WIDTH
  const gridHeight = rows.length * CELL_HEIGHT
  const heading = [labels.title, sheet.room_code, sheet.room_name].filter(Boolean).join(' · ')
  drawCenteredText(context, heading, width / 2, 21, width - 24, 22, { weight: 'bold' })
  if (total > 1) {
    const number = labels.page.replaceAll('{0}', page).replaceAll('{1}', total)
    drawCenteredText(context, number, width / 2, 46, width - 24, 15)
  }

  const side = podium === 'left' || podium === 'right'
  const podiumWidth = side ? 106 : gridWidth
  const podiumHeight = side ? gridHeight : PODIUM_BAR_HEIGHT
  const podiumX = podium === 'left' ? MARGIN_X : podium === 'right' ? gridX + gridWidth + PODIUM_GAP : gridX
  const podiumY = side ? gridY : podium === 'front' ? top - 54 : gridY + gridHeight + PODIUM_GAP
  strokeBox(context, podiumX, podiumY, podiumWidth, podiumHeight, 2, '#000')
  drawCenteredText(context, labels.podium, podiumX + podiumWidth / 2, podiumY + podiumHeight / 2,
    podiumWidth - 12, 16, { weight: 'bold', limit: 2 })

  strokeBox(context, left, top, ROW_HEADER_WIDTH, COL_HEADER_HEIGHT, 1, '#000')
  drawCenteredText(context, labels.coordinates, left + ROW_HEADER_WIDTH / 2,
    top + COL_HEADER_HEIGHT / 2, ROW_HEADER_WIDTH - 6, EXAM_LABEL_SIZE, { limit: 2, lineGap: 2 })
  columns.forEach((column, index) => {
    const x = gridX + index * EXAM_CELL_WIDTH
    strokeBox(context, x, top, EXAM_CELL_WIDTH, COL_HEADER_HEIGHT, 1, '#000')
    drawCenteredText(context, column, x + EXAM_CELL_WIDTH / 2, top + COL_HEADER_HEIGHT / 2, EXAM_CELL_WIDTH - 12, EXAM_LABEL_SIZE)
  })
  rows.forEach((row, index) => {
    const y = gridY + index * CELL_HEIGHT
    strokeBox(context, left, y, ROW_HEADER_WIDTH, CELL_HEIGHT, 1, '#000')
    drawCenteredText(context, row, left + ROW_HEADER_WIDTH / 2, y + CELL_HEIGHT / 2, ROW_HEADER_WIDTH - 12, 16)
    columns.forEach((column, colIndex) => {
      const x = gridX + colIndex * EXAM_CELL_WIDTH
      strokeBox(context, x, y, EXAM_CELL_WIDTH, CELL_HEIGHT, 1, '#000')
      const cell = cells.get(`${row}:${column}`)
      if (!cell) return
      const center = x + EXAM_CELL_WIDTH / 2
      const innerWidth = EXAM_CELL_WIDTH - 12
      if (cell.kind !== 'seat' || cell.disabled) {
        const state = cell.disabled && cell.kind === 'seat' ? 'closed' : cell.kind
        drawCenteredText(context, labels[state], center, y + CELL_HEIGHT / 2, innerWidth, EXAM_LABEL_SIZE)
        return
      }
      drawCenteredText(context, `${labels.seat} ${cell.seat_no}`, center, y + 12, innerWidth, EXAM_LABEL_SIZE)
      if (cell.name) {
        drawCenteredText(context, cell.name, center, y + 32, innerWidth, EXAM_LABEL_SIZE, { weight: 'bold' })
        drawCenteredText(context, cell.exam_no, center, y + 51, innerWidth, EXAM_LABEL_SIZE)
        drawCenteredText(context, cell.class_name, center, y + 69, innerWidth, EXAM_LABEL_SIZE)
      } else {
        drawCenteredText(context, labels.empty, center, y + 45, innerWidth, EXAM_LABEL_SIZE)
      }
    })
  })
  return { canvas, width, height }
}

export async function renderExamRoom(sheet, format, labels) {
  await document.fonts.ready
  const indexes = size => Array.from({ length: size }, (_, i) => sheet.teacher ? size - i : i + 1)
  const rows = indexes(sheet.rows)
  const columns = indexes(sheet.columns)
  const podium = sheet.teacher ? oppositePodium[sheet.podium] : sheet.podium
  const cells = new Map(sheet.cells.map(cell => [`${cell.row}:${cell.column}`, cell]))
  if (format === 'png') {
    const { canvas } = drawExamPage(sheet, labels, rows, columns, cells, podium, 1, 1)
    try {
      return await encodePng(canvas)
    } catch {
      throw new Error(labels.pngFailed)
    }
  }

  const { jsPDF } = await import('jspdf')
  const pdf = new jsPDF({ orientation: 'landscape', unit: 'mm', format: 'a4', compress: true })
  const { width: overheadWidth, height: overheadHeight } = examDimensions(0, 0, podium)
  const pageWidth = 297
  const pageHeight = 210
  const margin = 10
  const maxWidth = pageWidth - 2 * margin
  const maxHeight = pageHeight - 2 * margin
  // Keep seat labels at 8 pt or larger on the printed page.
  const minScale = (8 * 25.4 / 72) / EXAM_LABEL_SIZE
  const columnLimit = Math.floor((maxWidth / minScale - overheadWidth) / EXAM_CELL_WIDTH)
  const rowLimit = Math.floor((maxHeight / minScale - overheadHeight) / CELL_HEIGHT)
  const total = Math.ceil(columns.length / columnLimit) * Math.ceil(rows.length / rowLimit)
  let page = 0
  for (let row = 0; row < rows.length; row += rowLimit) {
    for (let col = 0; col < columns.length; col += columnLimit) {
      if (page > 0) pdf.addPage()
      const { canvas, width, height } = drawExamPage(sheet, labels, rows.slice(row, row + rowLimit),
        columns.slice(col, col + columnLimit), cells, podium, ++page, total)
      const scale = Math.min(maxWidth / width, maxHeight / height)
      const w = width * scale
      const h = height * scale
      pdf.addImage(canvas.toDataURL('image/png'), 'PNG', (pageWidth - w) / 2, (pageHeight - h) / 2, w, h,
        undefined, 'FAST')
    }
  }
  return pdf.output('arraybuffer')
}
