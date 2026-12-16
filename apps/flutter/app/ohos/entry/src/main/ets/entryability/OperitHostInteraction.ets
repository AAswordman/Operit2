import deviceInfo from '@ohos.deviceInfo';

/** Classifies interaction using the system's device type, independent of display size. */
export function hostInteractionMode(): string {
  switch (deviceInfo.deviceType) {
    case '2in1':
      return 'desktop';
    case 'default':
    case 'phone':
    case 'tablet':
      return 'touch';
    default:
      throw new Error(`Unsupported OpenHarmony device type: ${deviceInfo.deviceType}`);
  }
}
