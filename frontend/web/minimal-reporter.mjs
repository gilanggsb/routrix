export default class MinimalReporter {
  onBegin(_config, suite) {
    console.log(`Running ${suite.allTests().length} production auth tests`);
  }

  onTestEnd(test, result) {
    console.log(`${result.status === 'passed' ? 'PASS' : 'FAIL'}: ${test.title}`);
  }

  onEnd(result) {
    console.log(`Production auth suite: ${result.status}`);
  }

  printsToStdio() {
    return true;
  }
}
