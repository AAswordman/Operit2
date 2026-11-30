import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/settings/data/UsageFormatters.dart';

void main() {
  test('credit counts are grouped with at most two decimals and their unit', () {
    expect(formatQuotaAmount(1044.45, 'credits'), '1,044.45 credits');
    expect(formatQuotaAmount(3500, 'credits'), '3,500 credits');
    expect(formatQuotaAmount(0.5, 'credits'), '0.5 credits');
    expect(formatQuotaAmount(1000000.1, 'credits'), '1,000,000.1 credits');
    expect(formatQuotaAmount(77.23, null), '77.23');
    expect(formatQuotaAmount(77.23, ' '), '77.23');
  });
}
