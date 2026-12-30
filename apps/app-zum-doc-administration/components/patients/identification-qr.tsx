import { useEffect, useState } from 'react'
import QRCode from 'qrcode'
import { encodeIdentificationQr } from '@app-zum-doc/core/api'

export function IdentificationQr({
  doctorId,
  patientCode,
  label,
}: {
  doctorId: string,
  patientCode: string,
  label: string,
}) {
  const [source, setSource] = useState<string>('')

  useEffect(() => {
    let cancelled = false
    const payload = encodeIdentificationQr({
      type: 'identified',
      doctorId,
      patientCode,
    })
    void QRCode.toDataURL(payload, {
      margin: 1,
      width: 192,
    }).then((value) => {
      if (!cancelled) {
        setSource(value)
      }
    })
    return () => {
      cancelled = true
    }
  }, [doctorId, patientCode])

  if (source.length === 0) {
    return null
  }

  return (
    <img
      src={source}
      alt={label}
      className="size-48 rounded-md border border-border bg-white p-2"
    />
  )
}
