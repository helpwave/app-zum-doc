import { AppBar } from "@/components/app-bar"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import { useAzdTheme } from "@/hooks/useAzdTheme"
import { fetchDirectoryPractice } from "@/lib/directory"
import { requestCommunicationPermission } from "@/lib/mls/message-manager"
import { parseIdentificationQr } from "@app-zum-doc/core/api"
import { Button, ThemedText } from "@helpwave/hightide-native/components"
import {
  CameraView,
  useCameraPermissions,
  type BarcodeType,
} from "expo-camera"
import { useFocusEffect, useRouter, type Href } from "expo-router"
import { useCallback, useEffect, useRef, useState } from "react"
import { View } from "react-native"

const barcodeTypes: BarcodeType[] = ["qr"]

export default function ScanIdentificationScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const router = useRouter()
  const [permission, requestPermission] = useCameraPermissions()
  const [message, setMessage] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [cameraReady, setCameraReady] = useState(false)
  const [useEmbeddedCamera, setUseEmbeddedCamera] = useState(
    !CameraView.isModernBarcodeScannerAvailable,
  )
  const scanLock = useRef(false)

  const returnToSearch = useCallback(() => {
    if (router.canGoBack()) {
      router.back()
      return
    }
    router.replace("/doctor-search" as Href)
  }, [router])

  const acceptQr = useCallback((data: string) => {
    if (scanLock.current) {
      return
    }
    const payload = parseIdentificationQr(data)
    if (payload == null) {
      setMessage(t("identificationScanFailed"))
      return
    }
    scanLock.current = true
    setBusy(true)
    setMessage(null)
    void fetchDirectoryPractice(payload.doctorId).then(async (practice) => {
      if (payload.type === "identified") {
        await requestCommunicationPermission(practice.id, practice.name, payload.patientCode)
      }
      router.replace({
        pathname: "/doctor/[id]",
        params: { id: practice.id },
      })
    }).catch((error: unknown) => {
      scanLock.current = false
      setBusy(false)
      const text = error instanceof Error ? error.message : ""
      setMessage(text === "profile name is required" ? t("profileNameRequired") : t("identificationScanFailed"))
    })
  }, [router, t])

  const acceptQrRef = useRef(acceptQr)
  useEffect(() => {
    acceptQrRef.current = acceptQr
  }, [acceptQr])

  const openScanner = useCallback(() => {
    if (!CameraView.isModernBarcodeScannerAvailable) {
      setUseEmbeddedCamera(true)
      return
    }
    void CameraView.launchScanner({
      barcodeTypes,
      isGuidanceEnabled: true,
      isHighlightingEnabled: true,
    }).catch((error: unknown) => {
      const code = typeof error === "object" && error != null && "code" in error
        ? String(error.code)
        : ""
      const text = error instanceof Error ? error.message : ""
      const cancelled = code.toLowerCase().includes("cancel") || text.toLowerCase().includes("cancel")
      if (!cancelled) {
        setUseEmbeddedCamera(true)
      }
    })
  }, [])

  useEffect(() => {
    if (permission != null && !permission.granted && permission.canAskAgain) {
      void requestPermission()
    }
  }, [permission, requestPermission])

  useFocusEffect(useCallback(() => {
    if (!permission?.granted || useEmbeddedCamera) {
      return
    }
    openScanner()
    const subscription = CameraView.onModernBarcodeScanned(({ data, raw }) => {
      void CameraView.dismissScanner()
      acceptQrRef.current(typeof raw === "string" && raw.length > 0 ? raw : String(data ?? ""))
    })
    return () => {
      subscription.remove()
      void CameraView.dismissScanner()
    }
  }, [openScanner, permission?.granted, useEmbeddedCamera]))

  return (
    <View
      style={{
        flex: 1,
        backgroundColor: theme.colors.background.color,
      }}
    >
      <AppBar title={t("scanIdentificationCode")} />
      {permission?.granted ? (
        useEmbeddedCamera ? (
          <CameraView
            style={{ flex: 1 }}
            facing="back"
            mode="picture"
            autofocus={cameraReady ? "on" : "off"}
            barcodeScannerSettings={{ barcodeTypes }}
            onCameraReady={() => {
              setCameraReady(true)
            }}
            onBarcodeScanned={cameraReady
              ? ({ data, raw }) => {
                acceptQr(typeof raw === "string" && raw.length > 0 ? raw : String(data ?? ""))
              }
              : undefined}
          />
        ) : (
          <View
            style={{
              flex: 1,
              alignItems: "center",
              justifyContent: "center",
              paddingHorizontal: theme.spacing.lg,
              gap: theme.spacing.lg,
            }}
          >
            <ThemedText
              appearance="description"
              style={{
                ...theme.typography.body.md,
                textAlign: "center",
              }}
            >
              {message ?? (busy ? t("scanIdentificationHint") : t("scanIdentificationCode"))}
            </ThemedText>
            <Button
              disabled={busy}
              onPress={openScanner}
            >
              {t("scanIdentificationCode")}
            </Button>
            <Button
              variant="tonal"
              onPress={returnToSearch}
            >
              {t("back")}
            </Button>
          </View>
        )
      ) : (
        <View
          style={{
            flex: 1,
            alignItems: "center",
            justifyContent: "center",
            paddingHorizontal: theme.spacing.lg,
            gap: theme.spacing.lg,
          }}
        >
          <ThemedText
            appearance="description"
            style={{
              ...theme.typography.body.md,
              textAlign: "center",
            }}
          >
            {t("cameraPermissionDeniedQr")}
          </ThemedText>
          <Button
            onPress={() => {
              void requestPermission()
            }}
          >
            {t("openSettings")}
          </Button>
        </View>
      )}
      {useEmbeddedCamera && message ? (
        <ThemedText
          appearance="description"
          style={{
            ...theme.typography.body.md,
            textAlign: "center",
            paddingHorizontal: theme.spacing.lg,
            paddingVertical: theme.spacing.md,
          }}
        >
          {message}
        </ThemedText>
      ) : null}
    </View>
  )
}
