import { PracticeSetupStep } from '@/components/onboarding/practice-setup-step'

export function OnboardingStepper({
  onCompleted,
}: {
  onCompleted: () => void,
}) {
  return (
    <div className="flex items-center justify-center w-full h-dvh p-4">
      <div
        className="flex-col-4 p-4 rounded-2xl surface coloring-solid shadow-around-md overflow-hidden"
        style={{
          width: 'min(90vw, 30rem)',
          minWidth: 'min(90vw, 30rem)',
          maxWidth: 'min(90vw, 30rem)',
          height: 'min(90vh, 60rem)',
          minHeight: 'min(90vh, 60rem)',
          maxHeight: 'min(90vh, 60rem)',
        }}
      >
        <div className="flex-1 min-h-0 w-full">
          <PracticeSetupStep onCompleted={onCompleted} />
        </div>
      </div>
    </div>
  )
}
